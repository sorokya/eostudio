//! Good sample tiles for Paint's Client View.
//!
//! One rule chooses tiles for both the deterministic default place and the
//! seeded random place: a player-standable tile with drawn ground and a wide
//! ground margin, no row/overlay2 layer in front that would hide the subject,
//! and for a hiding-layer subject a tile where that same graphic layer is
//! already used. Maps with fewer than 200 drawn-ground tiles are skipped; if
//! nothing qualifies the conditions are relaxed one at a time.

use std::collections::HashSet;

use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    MapDocument, entity_coord, entity_coord_triples, entity_layer_by_role, entity_layer_records,
    enum_value_i32, graphic_cell, layer_fill_tile, map_tile_size, spec_grid,
};
use eostudio_core::project::Project;
use eostudio_core::record::RefValue;
use eostudio_core::schema::{DrawPass, EntityLayerDef, GraphicLayerDef, Schema};

use crate::client_view::ClientPlace;
use crate::map_edit::walkability;

/// Minimum drawn-ground tiles a map needs before its tiles are considered.
const MIN_MAP_GROUND: usize = 200;
/// Required contiguous drawn-ground tiles in each cardinal direction.
const GROUND_MARGIN: i32 = 8;
/// A map needs at least this many tiles in an axis to require the margin on it.
const MARGIN_MAP_SIDE: i32 = 2 * GROUND_MARGIN + 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rules {
    standable: bool,
    ground: bool,
    ground_margin: bool,
    clear_front: bool,
    layer_used: bool,
    map_ground_count: bool,
}

impl Rules {
    const STRICT: Self = Self {
        standable: true,
        ground: true,
        ground_margin: true,
        clear_front: true,
        layer_used: true,
        map_ground_count: true,
    };

    /// Drop one condition at a time from the strict rule.
    fn relaxed(level: usize) -> Self {
        let mut rules = Self::STRICT;
        match level {
            0 => {}
            1 => rules.map_ground_count = false,
            2 => rules.layer_used = false,
            3 => rules.clear_front = false,
            4 => rules.ground_margin = false,
            5 => rules.standable = false,
            6 => rules.ground = false,
            _ => {
                rules = Self {
                    standable: false,
                    ground: false,
                    ground_margin: false,
                    clear_front: false,
                    layer_used: false,
                    map_ground_count: false,
                }
            }
        }
        rules
    }
}

const RELAX_LEVELS: usize = 7;

/// Graphic layers that can hide the subject in front of it: the map
/// renderer's row pass (drawn between and after actors) and overlay2 pass
/// (drawn after the whole row pass), never ground or shadow
/// (`docs/rendering/map.md` §4). The layer's schema draw pass says this, so no
/// gfx library names are needed.
pub(crate) fn is_hiding_layer(layer: &GraphicLayerDef) -> bool {
    matches!(layer.pass, DrawPass::Row | DrawPass::Overlay2)
}

struct MapView<'a> {
    key: &'a Key,
    map: &'a MapDocument,
    width: i32,
    height: i32,
    ground: Vec<bool>,
    ground_count: usize,
    hiding_front: Vec<bool>,
    specs: Vec<Option<i32>>,
    warps: HashSet<(i32, i32)>,
}

impl<'a> MapView<'a> {
    fn new(
        key: &'a Key,
        map: &'a MapDocument,
        schema: &'a Schema,
        ground_layer: Option<&'a GraphicLayerDef>,
        hiding_layers: &[&'a GraphicLayerDef],
    ) -> Self {
        let (width, height) = map_tile_size(map, schema);
        let width = width.max(0);
        let height = height.max(0);
        let len = (width as usize).saturating_mul(height as usize);
        let mut ground = vec![false; len];
        if let Some(layer) = ground_layer {
            let fill = layer_fill_tile(map, layer);
            if fill >= 1 {
                ground.fill(true);
            }
            if let Some(stored) = map.graphic_layers.get(&layer.key) {
                for row in &stored.rows {
                    if row.y < 0 || row.y >= height {
                        continue;
                    }
                    for tile in &row.tiles {
                        if tile.x < 0 || tile.x >= width {
                            continue;
                        }
                        let index = row.y as usize * width as usize + tile.x as usize;
                        ground[index] = tile.graphic >= 1;
                    }
                }
            }
        }
        let ground_count = ground.iter().filter(|drawn| **drawn).count();
        let mut hiding_front = vec![false; len];
        for layer in hiding_layers {
            let mut used = vec![layer_fill_tile(map, layer) >= 1; len];
            if let Some(stored) = map.graphic_layers.get(&layer.key) {
                for row in &stored.rows {
                    if row.y < 0 || row.y >= height {
                        continue;
                    }
                    for tile in &row.tiles {
                        if tile.x < 0 || tile.x >= width {
                            continue;
                        }
                        used[row.y as usize * width as usize + tile.x as usize] = tile.graphic >= 1;
                    }
                }
            }
            for (combined, layer_used) in hiding_front.iter_mut().zip(used) {
                *combined |= layer_used;
            }
        }
        let mut specs = vec![None; len];
        if let Some((layer, grid)) = spec_grid(map, schema) {
            for row in &grid.rows {
                if row.y < 0 || row.y >= height {
                    continue;
                }
                for tile in &row.tiles {
                    if tile.x < 0 || tile.x >= width {
                        continue;
                    }
                    let index = row.y as usize * width as usize + tile.x as usize;
                    specs[index] = Some(enum_value_i32(schema, &layer.enum_name, &tile.value));
                }
            }
        }
        let mut warps = HashSet::new();
        if let Some(map_schema) = schema.map.as_ref() {
            for layer in map_schema
                .entity_layers
                .iter()
                .filter(|layer| layer.role.as_deref() == Some("warp"))
            {
                for record in entity_layer_records(map, &layer.key) {
                    if let Some(tile) = entity_coord(&layer.fields, record) {
                        warps.insert(tile);
                    }
                }
            }
        }
        Self {
            key,
            map,
            width,
            height,
            ground,
            ground_count,
            hiding_front,
            specs,
            warps,
        }
    }

    fn in_bounds(&self, tile: (i32, i32)) -> bool {
        tile.0 >= 0 && tile.1 >= 0 && tile.0 < self.width && tile.1 < self.height
    }

    fn ground_drawn(&self, tile: (i32, i32)) -> bool {
        self.in_bounds(tile) && self.ground[tile.1 as usize * self.width as usize + tile.0 as usize]
    }

    fn hiding_at(&self, tile: (i32, i32)) -> bool {
        self.in_bounds(tile)
            && self.hiding_front[tile.1 as usize * self.width as usize + tile.0 as usize]
    }

    fn standable(&self, tile: (i32, i32)) -> bool {
        if !self.in_bounds(tile) {
            return false;
        }
        if self.warps.contains(&tile) {
            return true;
        }
        let index = tile.1 as usize * self.width as usize + tile.0 as usize;
        walkability::player_standable(self.specs[index])
    }

    fn layer_used(&self, tile: (i32, i32), layer: &GraphicLayerDef) -> bool {
        if !self.in_bounds(tile) {
            return false;
        }
        graphic_cell(self.map, &layer.key, tile.0, tile.1)
            .unwrap_or_else(|| layer_fill_tile(self.map, layer))
            >= 1
    }

    fn tile_matches(
        &self,
        tile: (i32, i32),
        rules: Rules,
        subject_layer: Option<&GraphicLayerDef>,
    ) -> bool {
        if !self.in_bounds(tile) {
            return false;
        }
        if rules.standable && !self.standable(tile) {
            return false;
        }
        if rules.ground && !self.ground_drawn(tile) {
            return false;
        }
        if rules.ground_margin {
            if self.width >= MARGIN_MAP_SIDE {
                for dx in 1..=GROUND_MARGIN {
                    if !self.ground_drawn((tile.0 - dx, tile.1))
                        || !self.ground_drawn((tile.0 + dx, tile.1))
                    {
                        return false;
                    }
                }
            }
            if self.height >= MARGIN_MAP_SIDE {
                for dy in 1..=GROUND_MARGIN {
                    if !self.ground_drawn((tile.0, tile.1 - dy))
                        || !self.ground_drawn((tile.0, tile.1 + dy))
                    {
                        return false;
                    }
                }
            }
        }
        if rules.clear_front {
            for (dx, dy) in [(1, 0), (0, 1), (1, 1)] {
                if self.hiding_at((tile.0 + dx, tile.1 + dy)) {
                    return false;
                }
            }
        }
        if rules.layer_used
            && let Some(layer) = subject_layer
            && is_hiding_layer(layer)
            && !self.layer_used(tile, layer)
        {
            return false;
        }
        true
    }

    fn map_matches(&self, rules: Rules) -> bool {
        !rules.map_ground_count || self.ground_count >= MIN_MAP_GROUND
    }

    fn qualifying_tiles(
        &self,
        rules: Rules,
        subject_layer: Option<&GraphicLayerDef>,
    ) -> Vec<(i32, i32)> {
        if !self.map_matches(rules) {
            return Vec::new();
        }
        let mut tiles = Vec::new();
        for y in 0..self.height {
            for x in 0..self.width {
                if self.tile_matches((x, y), rules, subject_layer) {
                    tiles.push((x, y));
                }
            }
        }
        tiles
    }

    fn nearest_to_middle(
        &self,
        rules: Rules,
        subject_layer: Option<&GraphicLayerDef>,
    ) -> Option<ClientPlace> {
        if !self.map_matches(rules) {
            return None;
        }
        let cx2 = i64::from(self.width) - 1;
        let cy2 = i64::from(self.height) - 1;
        let mut best: Option<(i64, (i32, i32))> = None;
        for y in 0..self.height {
            for x in 0..self.width {
                let tile = (x, y);
                if !self.tile_matches(tile, rules, subject_layer) {
                    continue;
                }
                let dx = 2 * i64::from(x) - cx2;
                let dy = 2 * i64::from(y) - cy2;
                let distance = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
                let better = match best {
                    None => true,
                    Some((old, (ox, oy))) => {
                        distance < old || (distance == old && (y < oy || (y == oy && x < ox)))
                    }
                };
                if better {
                    best = Some((distance, tile));
                }
            }
        }
        best.map(|(_, (x, y))| ClientPlace {
            map: self.key.clone(),
            x,
            y,
        })
    }
}

fn warp_count(map: &MapDocument, layer: &EntityLayerDef) -> usize {
    entity_layer_records(map, &layer.key).len()
}

/// Number of different other maps this map's warps lead to. The destination
/// map comes from the warp record's map reference field (the `coord_map` role
/// paired with its `coord_x`/`coord_y`), never a field name. A warp back to
/// this map is not another map.
fn warp_connections(
    project: &Project,
    map_key: &Key,
    map: &MapDocument,
    layer: &EntityLayerDef,
    map_table: &str,
) -> usize {
    let mut destinations = HashSet::new();
    for record in entity_layer_records(map, &layer.key) {
        for triple in entity_coord_triples(layer, record) {
            if triple.table.as_deref() != Some(map_table) {
                continue;
            }
            let RefValue::Key(destination) = &triple.map else {
                continue;
            };
            if destination != map_key && project.map_documents.contains_key(destination) {
                destinations.insert(destination.clone());
            }
        }
    }
    destinations.len()
}

fn ordered_maps<'a>(project: &'a Project, schema: &'a Schema) -> Vec<(&'a Key, &'a MapDocument)> {
    let warp_layer = entity_layer_by_role(schema, "warp");
    let map_table = schema.table.as_str();
    let mut maps: Vec<(usize, usize, &'a Key, &'a MapDocument)> = project
        .map_documents
        .iter()
        .map(|(key, map)| {
            let connections = warp_layer.map_or(0, |layer| {
                warp_connections(project, key, map, layer, map_table)
            });
            let warps = warp_layer.map_or(0, |layer| warp_count(map, layer));
            (connections, warps, key, map)
        })
        .collect();
    maps.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| right.1.cmp(&left.1))
            .then_with(|| left.2.as_str().cmp(right.2.as_str()))
    });
    maps.into_iter()
        .map(|(_, _, key, map)| (key, map))
        .collect()
}

fn schema_layers(schema: &Schema) -> (Option<&GraphicLayerDef>, Vec<&GraphicLayerDef>) {
    let Some(map_schema) = schema.map.as_ref() else {
        return (None, Vec::new());
    };
    let ground = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.pass == DrawPass::Ground)
        .or_else(|| map_schema.graphic_layers.first());
    let hiding = map_schema
        .graphic_layers
        .iter()
        .filter(|layer| is_hiding_layer(layer))
        .collect();
    (ground, hiding)
}

fn layer_for_key<'a>(project: &'a Project, key: Option<&str>) -> Option<&'a GraphicLayerDef> {
    let key = key?;
    let schema = project.map_schema()?;
    schema
        .map
        .as_ref()?
        .graphic_layers
        .iter()
        .find(|layer| layer.key == key)
}

fn candidate_place(
    project: &Project,
    layer_key: Option<&str>,
    chooser: impl Fn(&MapView<'_>, Rules, Option<&GraphicLayerDef>) -> Option<(i32, i32)>,
) -> Option<ClientPlace> {
    let schema = project.map_schema()?;
    let (ground, hiding) = schema_layers(schema);
    let subject_layer = layer_for_key(project, layer_key);
    let maps = ordered_maps(project, schema);
    if maps.is_empty() {
        return None;
    }
    for level in 0..=RELAX_LEVELS {
        let rules = Rules::relaxed(level);
        for (key, map) in &maps {
            let view = MapView::new(key, map, schema, ground, &hiding);
            if let Some((x, y)) = chooser(&view, rules, subject_layer) {
                return Some(ClientPlace {
                    map: (*key).clone(),
                    x,
                    y,
                });
            }
        }
    }
    // Last resort: any tile on any map, even one without ground.
    let (key, map) = maps.first()?;
    let (width, height) = map_tile_size(map, schema);
    if width > 0 && height > 0 {
        Some(ClientPlace {
            map: (*key).clone(),
            x: width / 2,
            y: height / 2,
        })
    } else {
        None
    }
}

fn nearest_place(project: &Project, layer_key: Option<&str>) -> Option<ClientPlace> {
    candidate_place(project, layer_key, |view, rules, layer| {
        view.nearest_to_middle(rules, layer)
            .map(|place| (place.x, place.y))
    })
}

/// Deterministic default place: the map whose warps lead to the most
/// different other maps (then the most warps, then key order) that has a
/// qualifying tile, nearest to that map's middle.
pub(crate) fn default_place_for(project: &Project, layer_key: Option<&str>) -> Option<ClientPlace> {
    nearest_place(project, layer_key)
}

/// Seeded random qualifying place, never repeating `current` when another
/// qualifying tile exists.
pub(crate) fn random_place_for(
    project: &Project,
    current: Option<&ClientPlace>,
    seed: u64,
    layer_key: Option<&str>,
) -> Option<ClientPlace> {
    let schema = project.map_schema()?;
    let (ground, hiding) = schema_layers(schema);
    let subject_layer = layer_for_key(project, layer_key);
    let mut maps = ordered_maps(project, schema);
    if maps.is_empty() {
        return None;
    }
    let mut rng = SplitMix64(seed ^ 0xa076_1d64_78bd_642f);
    for attempt in 0..16u64 {
        // Shuffle the map order deterministically for this seed/attempt.
        for index in (1..maps.len()).rev() {
            let swap = (rng.next() % (index as u64 + 1)) as usize;
            maps.swap(index, swap);
        }
        for level in 0..=RELAX_LEVELS {
            let rules = Rules::relaxed(level);
            for (key, map) in &maps {
                let view = MapView::new(key, map, schema, ground, &hiding);
                let mut tiles = view.qualifying_tiles(rules, subject_layer);
                if tiles.is_empty() {
                    continue;
                }
                let repeats = current.filter(|old| &old.map == *key);
                let pick = |rng: &mut SplitMix64, tiles: &[(i32, i32)]| -> (i32, i32) {
                    tiles[(rng.next() % tiles.len() as u64) as usize]
                };
                let mut tile = pick(&mut rng, &tiles);
                if repeats.is_some_and(|old| (old.x, old.y) == tile) {
                    if tiles.len() > 1 {
                        tiles.retain(|candidate| *candidate != tile);
                        tile = pick(&mut rng, &tiles);
                    } else if attempt < 15 {
                        continue;
                    }
                }
                let place = ClientPlace {
                    map: (*key).clone(),
                    x: tile.0,
                    y: tile.1,
                };
                if current == Some(&place) && attempt < 15 {
                    continue;
                }
                return Some(place);
            }
        }
    }
    nearest_place(project, layer_key)
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}
