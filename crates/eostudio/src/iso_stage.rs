//! Reusable isometric preview stage for graphics documents.
//!
//! The stage fills the whole preview viewport with the real ground tile
//! repeated on the isometric lattice, draws the iso grid lines over it, and
//! anchors actors/effects on the centre tile the way the map renderer does:
//!
//! - tile top-left: `(32*x - 32*y + 278, 16*x + 16*y + 134)`
//!   (`TMainForm.cpp:1589-1594`, `docs/rendering/map.md` §2.2);
//! - NPCs: tile origin `+(31, 40)` in 0.3.x, `+(32, 40)` in 0.0.28
//!   (`TMainForm.cpp:2084-2085`, `V/Gfx_npcs.cpp:66-67`,
//!   `docs/rendering/actors.md` §1.2);
//! - players: tile origin `+(23, -40)` (`Gfx_global_sprites.cpp:464-465`,
//!   `docs/rendering/actors.md` §2.4);
//! - actor effects: tile origin `+(31, -14)` (`TMainForm.cpp:1768-1773`,
//!   `docs/rendering/effects.md` §3.4).
//!
//! The preview ground tile is chosen from the project's schema-driven ground
//! graphic layer using that layer's `gfx` library and `resource_offset`
//! (`docs/rendering/map.md` §3.1). The client's item-slot pillow resource is
//! never a ground tile, so it is excluded.

use eostudio_core::project::Project;
use eostudio_core::schema::DrawPass;
use eostudio_render::{BitmapRef, BitmapSource, IRect, Line, Scene, Sprite};

/// The item-slot pillow resource in the map tile library (`TileBitmap_ItemSlot = 100`,
/// `Gfxprotection.h:6`); never a ground tile.
pub const PILLOW_RESOURCE: u32 = 100;
/// Ground tile bitmap size (`docs/rendering/map.md` §2.2).
pub const GROUND_TILE_SIZE: (u32, u32) = (64, 32);
/// Grid line colour used by the preview stage (muted blue-grey).
const GRID_COLOR: [u8; 3] = [76, 96, 128];
const GRID_ALPHA: u8 = 150;
/// Subtle outline colour for the centre tile.
const CENTRE_COLOR: [u8; 3] = [196, 206, 148];
const CENTRE_ALPHA: u8 = 210;

/// The screen anchor (top-left of the centre tile's 64×32 diamond) for a
/// preview `width` × `height` pixels, matching `ActorPreview::new`.
pub const fn stage_anchor(width: i32, height: i32) -> (i32, i32) {
    (width / 2 - 32, height / 2 - 16)
}

/// A built isometric stage: the scene (tiled ground and grid lines) and the
/// centre tile's top-left anchor, the origin actor builders take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsoStage {
    pub scene: Scene,
    pub anchor: (i32, i32),
    pub ground: Option<BitmapRef>,
}

/// Whether `tile` is a usable preview ground tile: a single-frame 64×32
/// bitmap from the ground layer's library with visible (non-black) pixels.
/// Animated ground sheets must not be drawn whole as one tile; the item-slot
/// pillow resource is never ground.
fn is_usable_ground_tile(source: &dyn BitmapSource, tile: BitmapRef, gfx: u16) -> Option<bool> {
    if tile.gfx != gfx || tile.id == PILLOW_RESOURCE || source.size(tile) != Some(GROUND_TILE_SIZE)
    {
        return None;
    }
    let image = source.pixels(tile)?;
    let pixels = image.pixels.as_chunks::<4>().0;
    let mut visible = false;
    let mut has_black = false;
    for pixel in pixels {
        if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
            has_black = true;
        } else {
            visible = true;
        }
    }
    visible.then_some(has_black)
}

/// Picks a real map ground tile for previews from the project's schema-driven
/// ground graphic layer, sorted by frequency then graphic id. Only
/// single-frame 64×32 tiles with visible non-black pixels are accepted, never
/// the item-slot pillow resource. Prefers a tile without black pixels when one
/// exists. Returns `None` if no candidate has a decoded bitmap.
pub fn ground_tile(project: &Project, source: &dyn BitmapSource) -> Option<BitmapRef> {
    let schema = project.map_schema()?;
    let map_schema = schema.map.as_ref()?;
    let layer = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.pass == DrawPass::Ground)
        .or_else(|| map_schema.graphic_layers.first())?;
    let gfx = layer.gfx.strip_prefix("gfx")?.parse::<u16>().ok()?;
    let mut counts: std::collections::BTreeMap<i32, usize> = std::collections::BTreeMap::new();
    for map in project.map_documents.values() {
        let Some(graphic_layer) = map.graphic_layers.get(&layer.key) else {
            continue;
        };
        for row in &graphic_layer.rows {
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
        .filter_map(|(graphic, _)| {
            u32::try_from(graphic)
                .ok()?
                .checked_add(u32::try_from(layer.resource_offset).ok()?)
        })
        .collect();
    // Fallback candidates from the project store (never the pillow).
    let mut stored: Vec<u32> = project
        .gfx_ids(&layer.gfx)
        .into_iter()
        .filter(|id| *id != PILLOW_RESOURCE)
        .collect();
    stored.sort_unstable();
    for id in stored {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let mut with_black: Option<BitmapRef> = None;
    for id in ids {
        let reference = BitmapRef::new(gfx, id);
        let Some(has_black) = is_usable_ground_tile(source, reference, gfx) else {
            continue;
        };
        if !has_black {
            return Some(reference);
        }
        if with_black.is_none() {
            with_black = Some(reference);
        }
    }
    with_black
}

/// The lattice positions of every 64×32 ground tile whose footprint
/// intersects the `width` × `height` viewport, sorted in map row order.
fn visible_tile_origins(anchor: (i32, i32), width: i32, height: i32) -> Vec<(i32, i32)> {
    // Tile `(dx, dy)` has top-left `anchor + (32*(dx-dy), 16*(dx+dy))`.
    let u_min = (-(anchor.0 + 64)).div_euclid(32);
    let u_max = (width - anchor.0).div_euclid(32);
    let v_min = (-(anchor.1 + 32)).div_euclid(16);
    let v_max = (height - anchor.1).div_euclid(16);
    let mut origins = Vec::new();
    for v in v_min..=v_max {
        for u in u_min..=u_max {
            if (u + v).rem_euclid(2) != 0 {
                continue;
            }
            let dx = (u + v) / 2;
            let dy = (v - u) / 2;
            let x = anchor.0 + 32 * (dx - dy);
            let y = anchor.1 + 16 * (dx + dy);
            if x + 64 > 0 && x < width && y + 32 > 0 && y < height {
                origins.push((dy, dx, x, y));
            }
        }
    }
    origins.sort_by_key(|&(dy, dx, _, _)| (dy, dx));
    origins.into_iter().map(|(_, _, x, y)| (x, y)).collect()
}

/// Builds the isometric stage for a `width` × `height` preview.
///
/// Every ground-tile diamond intersecting the viewport is drawn, so there is
/// no empty/black background; grid lines are drawn over the ground and the
/// centre tile gets a subtle brighter outline.
pub fn iso_stage(
    source: &dyn BitmapSource,
    ground: Option<BitmapRef>,
    width: i32,
    height: i32,
) -> IsoStage {
    iso_stage_with_tile(source, ground.map(|tile| (tile, None)), width, height)
}

/// Like [`iso_stage`], but tiles an explicit tile bitmap and optional frame
/// crop across the isometric lattice. Used by the Map Tiles preview so the
/// selected tile (including an animated sheet's current frame) repeats over
/// the whole preview (`docs/rendering/map.md` §1.1, §6.1).
pub fn iso_stage_with_tile(
    source: &dyn BitmapSource,
    tile: Option<(BitmapRef, Option<IRect>)>,
    width: i32,
    height: i32,
) -> IsoStage {
    let anchor = stage_anchor(width, height);
    let mut scene = Scene::new();
    if let Some((bitmap, src_rect)) = tile
        && let Some(image) = source.pixels(bitmap)
    {
        let (x0, y0, x1, y1) = match src_rect {
            Some(rect) => {
                let left = rect.x.max(0) as u32;
                let top = rect.y.max(0) as u32;
                let right = rect.right().max(0).min(image.width as i32) as u32;
                let bottom = rect.bottom().max(0).min(image.height as i32) as u32;
                (left, top, right, bottom)
            }
            None => (0, 0, image.width, image.height),
        };
        let mut sum = [0u64; 3];
        let mut count = 0u64;
        for y in y0..y1 {
            for x in x0..x1 {
                if let Some(pixel) = image.pixel(x, y)
                    && (pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
                {
                    sum[0] += u64::from(pixel[0]);
                    sum[1] += u64::from(pixel[1]);
                    sum[2] += u64::from(pixel[2]);
                    count += 1;
                }
            }
        }
        if count > 0 {
            scene.clear = Some([
                sum[0].checked_div(count).unwrap_or(0) as u8,
                sum[1].checked_div(count).unwrap_or(0) as u8,
                sum[2].checked_div(count).unwrap_or(0) as u8,
            ]);
        }
    }
    let origins = visible_tile_origins(anchor, width, height);
    if let Some((tile, src_rect)) = tile
        && source.size(tile).is_some()
    {
        for &(x, y) in &origins {
            scene.sprites.push(Sprite {
                src: tile,
                src_rect,
                dst: (x, y),
                flip_x: false,
                blend: eostudio_render::Blend::Keyed,
            });
        }
    }
    let draw_edge = |scene: &mut Scene, start: (i32, i32), end: (i32, i32), color, alpha| {
        scene.lines.push(Line::new(start, end, color, alpha));
    };
    for &(x, y) in &origins {
        let top = (x + 32, y);
        let right = (x + 64, y + 16);
        let bottom = (x + 32, y + 32);
        let left = (x, y + 16);
        // Each lattice edge is shared: draw the top-left and top-right edges
        // of every tile so every edge is covered once.
        draw_edge(&mut scene, top, left, GRID_COLOR, GRID_ALPHA);
        draw_edge(&mut scene, top, right, GRID_COLOR, GRID_ALPHA);
        let _ = bottom;
    }
    // Subtle outline around the centre tile.
    let top = (anchor.0 + 32, anchor.1);
    let right = (anchor.0 + 64, anchor.1 + 16);
    let bottom = (anchor.0 + 32, anchor.1 + 32);
    let left = (anchor.0, anchor.1 + 16);
    for (start, end) in [(top, right), (right, bottom), (bottom, left), (left, top)] {
        draw_edge(&mut scene, start, end, CENTRE_COLOR, CENTRE_ALPHA);
    }
    IsoStage {
        scene,
        anchor,
        ground: tile.map(|(bitmap, _)| bitmap),
    }
}

/// Appends actor/effect sprites to a built stage and returns the scene.
pub fn with_sprites(mut stage: IsoStage, sprites: impl IntoIterator<Item = Sprite>) -> Scene {
    stage.scene.sprites.extend(sprites);
    stage.scene
}
