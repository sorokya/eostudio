//! Reusable isometric preview stage for graphics documents.
//!
//! The item editor's ground preview established the look: a real ground tile
//! under the centred tile diamond plus the iso grid lines from
//! `docs/rendering/map.md` §2.2. This module builds the same stage for every
//! actor/effect preview in a graphics library document, anchored the way the
//! map renderer places actors on the centre tile:
//!
//! - tile top-left: `(32*x - 32*y + 278, 16*x + 16*y + 134)`
//!   (`TMainForm.cpp:1589-1594`, `docs/rendering/map.md` §2.2);
//! - NPCs: tile origin `+(31, 40)` (`TMainForm.cpp:2084-2085`,
//!   `docs/rendering/actors.md` §1.2);
//! - players: tile origin `+(32, -32)` (`Gfx_global_sprites.cpp:464-465`,
//!   `docs/rendering/actors.md` §2.4);
//! - actor effects: tile origin `+(31, -14)` (`TMainForm.cpp:1768-1773`,
//!   `docs/rendering/effects.md` §3.4).
//!
//! The ground tile is the most common non-zero ground graphic across the
//! project's maps, mapped to `gfx003` resource `g + 100`
//! (`Gfx_maptiles.cpp:66`, `docs/rendering/map.md` §3.1). Resource 100 is the
//! item-slot pillow, never a ground tile, so it is excluded.

use eostudio_core::project::Project;
use eostudio_render::{BitmapRef, BitmapSource, Line, Scene, Sprite};

/// The map-tiles graphics library number (`GfxLibrary_MapTiles = 3`).
pub const MAP_TILES_GFX: u16 = 3;
/// The item-slot pillow resource in `gfx003` (`TileBitmap_ItemSlot = 100`,
/// `Gfxprotection.h:6`); never a ground tile.
pub const PILLOW_RESOURCE: u32 = 100;
/// Ground tile bitmap size (`docs/rendering/map.md` §2.2).
pub const GROUND_TILE_SIZE: (u32, u32) = (64, 32);
/// Grid line colour used by the preview stage (muted blue-grey).
const GRID_COLOR: [u8; 3] = [76, 96, 128];
const GRID_ALPHA: u8 = 150;

/// The screen anchor (top-left of the centre tile's 64×32 diamond) for a
/// preview `width` × `height` pixels, matching `ActorPreview::new`.
pub const fn stage_anchor(width: i32, height: i32) -> (i32, i32) {
    (width / 2 - 32, height / 2 - 16)
}

/// A built isometric stage: the scene (clear colour, ground tile, grid lines)
/// and the centre tile's top-left anchor, the origin actor builders take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsoStage {
    pub scene: Scene,
    pub anchor: (i32, i32),
    pub ground: Option<BitmapRef>,
}

/// Picks a real ground tile for previews: the most common non-zero ground
/// graphic in the project's maps, sorted by frequency then graphic id. Falls
/// back to the first usable 64×32 `gfx003` bitmap other than the pillow when
/// no map has ground data. Returns `None` if no candidate has a decoded
/// bitmap.
pub fn ground_tile(project: &Project, source: &dyn BitmapSource) -> Option<BitmapRef> {
    let mut counts: std::collections::BTreeMap<i32, usize> = std::collections::BTreeMap::new();
    for map in project.maps.values() {
        let Some(layer) = map.graphic_layers.first() else {
            continue;
        };
        for row in &layer.rows {
            for tile in &row.tiles {
                if tile.graphic > 0 {
                    *counts.entry(tile.graphic).or_insert(0) += 1;
                }
            }
        }
    }
    let mut candidates: Vec<(i32, usize)> = counts.into_iter().collect();
    candidates.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    let mut ids: Vec<u32> = candidates
        .into_iter()
        .filter_map(|(graphic, _)| u32::try_from(graphic).ok()?.checked_add(100))
        .collect();
    // Fallback candidates from the project store (never the pillow).
    let mut stored: Vec<u32> = project
        .gfx_ids("gfx003")
        .into_iter()
        .filter(|id| *id != PILLOW_RESOURCE)
        .collect();
    stored.sort_unstable();
    for id in stored {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.into_iter().find_map(|id| {
        if id == PILLOW_RESOURCE {
            return None;
        }
        let reference = BitmapRef::new(MAP_TILES_GFX, id);
        if source.size(reference) != Some(GROUND_TILE_SIZE) {
            return None;
        }
        let image = source.pixels(reference)?;
        image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
            .then_some(reference)
    })
}

/// Builds the isometric stage for a `width` × `height` preview with
/// `width_tiles` × `height_tiles` of iso grid lines around the centre tile.
///
/// The centre tile is drawn with `ground` when supplied; the grid is centred
/// on the same tile, with each diamond at
/// `anchor + (32*dx - 32*dy, 16*dx + 16*dy)` (`docs/rendering/map.md` §2.2).
pub fn iso_stage(
    source: &dyn BitmapSource,
    ground: Option<BitmapRef>,
    width_tiles: i32,
    height_tiles: i32,
    width: i32,
    height: i32,
) -> IsoStage {
    let anchor = stage_anchor(width, height);
    let mut scene = Scene::new();
    if let Some(tile) = ground
        && source.size(tile).is_some()
    {
        scene.sprites.push(Sprite::new(tile, anchor));
    }
    let width_tiles = width_tiles.max(1);
    let height_tiles = height_tiles.max(1);
    let x0 = -(width_tiles / 2);
    let y0 = -(height_tiles / 2);
    for dy in y0..y0 + height_tiles {
        for dx in x0..x0 + width_tiles {
            let x = anchor.0 + 32 * dx - 32 * dy;
            let y = anchor.1 + 16 * dx + 16 * dy;
            let corners = [(x + 32, y), (x + 64, y + 16), (x + 32, y + 32), (x, y + 16)];
            for edge in 0..4 {
                let start = corners[edge];
                let end = corners[(edge + 1) % 4];
                scene
                    .lines
                    .push(Line::new(start, end, GRID_COLOR, GRID_ALPHA));
            }
        }
    }
    IsoStage {
        scene,
        anchor,
        ground,
    }
}

/// Appends actor/effect sprites to a built stage and returns the scene.
pub fn with_sprites(mut stage: IsoStage, sprites: impl IntoIterator<Item = Sprite>) -> Scene {
    stage.scene.sprites.extend(sprites);
    stage.scene
}
