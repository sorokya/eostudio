//! Walkability overlay for the map editor (plan 3, "Seeing").
//!
//! Tiles are classified with the 0.3.29K client's map walk rules:
//!
//! - `MapController::LoadMap` marks explicit Wall (0) and Edge (18) tiles
//!   blocked, gives stored specs 1..=16 and 20..=28 a tile-spec object, and
//!   leaves FakeWall/Jump/Water/Arena/traps as spec objects without blocking
//!   (`../eo-verity/client/game-0.3.29k/Mapprotection.cpp:236-275`).
//! - `MapController::IsBlocked` blocks a tile with `blocked` or a tile spec,
//!   except the open-door / passable specs (stored 10 and 12 load as TileSpec
//!   9/11) (`Mapprotection.cpp:530-561`; `Mapobject.h:4-70`).
//! - Stored NPC Boundary (17) is neither blocked nor a client tile spec, so
//!   players can walk over it (`Mapprotection.cpp:236-275`). On the server,
//!   NPC movement calls `GetTileBlock(..., false)` and is blocked by it, while
//!   the player's own step passes `ignore_spec_block = true`
//!   (`../eo-verity/server/src/game/Npccontrol.cpp:503-786`,
//!   `Packets.cpp:10159`, `Mapcontrol.cpp:594-640`).
//! - Warps are loaded after specs and clear `blocked` and `has_tile_spec` on
//!   their tile; a warp with a door can be opened, so the overlay treats every
//!   warp source tile as open (`Mapprotection.cpp:277-309`).
//!
//! Reachability uses the client's four-neighbour pathfinder steps
//! (`client/game-0.3.29k/Pathfinder.cpp:76-139`) from this map's relog
//! position (when set and inside the map,
//! `../eo-verity/server/src/game/Mapcontrol.cpp:339-355`) and from every warp
//! landing tile that points here. A blocked landing or relog tile is still
//! where the player stands, so the search starts there and expands to
//! passable neighbours. When a map has no valid start, open tiles are not
//! marked unreachable.

use std::collections::{HashSet, VecDeque};

use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, entity_coord, entity_coord_triples, entity_layer_by_role,
    entity_layer_records, enum_value_i32, map_height, map_relog_position, map_width, spec_grid,
};
use eostudio_core::project::Project;
use eostudio_core::record::RefValue;
use eostudio_core::schema::Schema;
use eostudio_render::map::{WalkabilityKind, WalkabilityOverlay};

#[cfg(test)]
std::thread_local! {
    /// Per-test-thread counter so parallel map tests cannot perturb the
    /// walkability cache assertions.
    static COMPUTED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn computed_count() -> u64 {
    COMPUTED.with(std::cell::Cell::get)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellKind {
    Open,
    NpcsBlocked,
    Blocked,
}

/// Client walk classification of one stored tile-spec value.
fn spec_kind(spec: Option<i32>) -> CellKind {
    let Some(spec) = spec else {
        return CellKind::Open;
    };
    // MapTileSpec stored values (`Mapobject.h:4-36`). `LoadMap` treats 0 and
    // 18 as blocked; 17 (NPC Boundary) is left open to players; 1..=16 and
    // 20..=28 have `has_tile_spec`; in `IsBlocked` stored 10
    // (TileSpec_OpenDoor=9) and 12 (TileSpec_Passable=11) are open.
    if spec == 0 || spec == 18 {
        return CellKind::Blocked;
    }
    if spec == 17 {
        return CellKind::NpcsBlocked;
    }
    if (1..=16).contains(&spec) {
        return if spec == 10 || spec == 12 {
            CellKind::Open
        } else {
            CellKind::Blocked
        };
    }
    if (20..=28).contains(&spec) {
        return CellKind::Blocked;
    }
    CellKind::Open
}

/// Whether a player can stand on a tile with the stored `spec` (warp source
/// tiles are handled by the caller and are always open).
pub(crate) fn player_standable(spec: Option<i32>) -> bool {
    matches!(spec_kind(spec), CellKind::Open | CellKind::NpcsBlocked)
}

fn warp_source_tiles(map: &CoreMapDocument, schema: &Schema) -> HashSet<(i32, i32)> {
    let Some(layer) = entity_layer_by_role(schema, "warp") else {
        return HashSet::new();
    };
    entity_layer_records(map, &layer.key)
        .iter()
        .filter_map(|record| entity_coord(&layer.fields, record))
        .collect()
}

fn inbound_landing_tiles(project: &Project, schema: &Schema, map_key: &Key) -> Vec<(i32, i32)> {
    let Some(layer) = entity_layer_by_role(schema, "warp") else {
        return Vec::new();
    };
    let target = RefValue::Key(map_key.clone());
    let mut starts = Vec::new();
    let mut keys: Vec<&Key> = project.map_documents.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let map = &project.map_documents[key];
        for record in entity_layer_records(map, &layer.key) {
            for triple in entity_coord_triples(layer, record) {
                if triple.map == target {
                    starts.push((triple.x, triple.y));
                }
            }
        }
    }
    starts
}

/// Computes the tinted cells for `map_key`: blocked, NPCs-blocked and
/// unreachable tiles in row-major order.
pub fn compute(project: &Project, map_key: &Key, schema: &Schema) -> WalkabilityOverlay {
    #[cfg(test)]
    COMPUTED.with(|count| count.set(count.get() + 1));
    let Some(map) = project.map_documents.get(map_key) else {
        return WalkabilityOverlay::default();
    };
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    if width < 0 || height < 0 {
        return WalkabilityOverlay::default();
    }
    let cols = (width + 1) as usize;
    let rows = (height + 1) as usize;
    let mut specs: Vec<Option<i32>> = vec![None; cols * rows];
    if let Some((layer, grid)) = spec_grid(map, schema) {
        for row in &grid.rows {
            if row.y < 0 || row.y > height {
                continue;
            }
            for tile in &row.tiles {
                if tile.x < 0 || tile.x > width {
                    continue;
                }
                specs[row.y as usize * cols + tile.x as usize] =
                    Some(enum_value_i32(schema, &layer.enum_name, &tile.value));
            }
        }
    }
    let warp_sources = warp_source_tiles(map, schema);
    let in_map =
        |tile: (i32, i32)| tile.0 >= 0 && tile.1 >= 0 && tile.0 <= width && tile.1 <= height;
    let kind_at = |tile: (i32, i32)| -> CellKind {
        if !in_map(tile) {
            return CellKind::Blocked;
        }
        if warp_sources.contains(&tile) {
            return CellKind::Open;
        }
        spec_kind(specs[tile.1 as usize * cols + tile.0 as usize])
    };
    let player_passable = |kind: CellKind| matches!(kind, CellKind::Open | CellKind::NpcsBlocked);

    let mut starts: Vec<(i32, i32)> = inbound_landing_tiles(project, schema, map_key);
    if let Some(relog) = map_relog_position(map, schema) {
        starts.push(relog);
    }
    starts.retain(|tile| in_map(*tile));
    starts.sort_unstable();
    starts.dedup();
    let has_starts = !starts.is_empty();
    let mut reachable = vec![false; cols * rows];
    if has_starts {
        let mut queue = VecDeque::new();
        for start in starts {
            let index = start.1 as usize * cols + start.0 as usize;
            // A blocked landing or relog tile is still where the player
            // stands, so mark it reached and spread from it.
            if !reachable[index] {
                reachable[index] = true;
                queue.push_back(start);
            }
        }
        while let Some(tile) = queue.pop_front() {
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let next = (tile.0 + dx, tile.1 + dy);
                if !in_map(next) || !player_passable(kind_at(next)) {
                    continue;
                }
                let index = next.1 as usize * cols + next.0 as usize;
                if !reachable[index] {
                    reachable[index] = true;
                    queue.push_back(next);
                }
            }
        }
    }

    let mut overlay = WalkabilityOverlay::default();
    for y in 0..=height {
        for x in 0..=width {
            let tile = (x, y);
            match kind_at(tile) {
                CellKind::Blocked => overlay.cells.push((tile, WalkabilityKind::Blocked)),
                CellKind::NpcsBlocked => {
                    overlay.cells.push((tile, WalkabilityKind::NpcsBlocked));
                }
                CellKind::Open if has_starts => {
                    let index = y as usize * cols + x as usize;
                    if !reachable[index] {
                        overlay.cells.push((tile, WalkabilityKind::Unreachable));
                    }
                }
                CellKind::Open => {}
            }
        }
    }
    overlay
}
