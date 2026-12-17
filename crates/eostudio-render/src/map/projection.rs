//! Map view projection and hit testing (`docs/rendering/map.md` §2).
//!
//! The client draws the map in view-space pixels with the centre tile at
//! `(278, 134)` when idle (`map.md` §2.2, `TMainForm.cpp:1562-1563` and
//! `Mapprotection.cpp:1206-1207`).

use eostudio_core::map_model::{MapDocument, map_height, map_width};
use eostudio_core::schema::Schema;

/// View-space x of tile `(centre, centre)` at idle scroll
/// (`docs/rendering/map.md` §2.2, `TMainForm.cpp:1562-1563`).
pub const VIEW_ORIGIN_X: i32 = 278;
/// View-space y of tile `(centre, centre)` at idle scroll
/// (`docs/rendering/map.md` §2.2, `TMainForm.cpp:1563`).
pub const VIEW_ORIGIN_Y: i32 = 134;
/// Width of one tile footprint in view pixels (`map.md` §2.2).
pub const TILE_WIDTH: i32 = 64;
/// Height of one tile footprint in view pixels (`map.md` §2.2).
pub const TILE_HEIGHT: i32 = 32;

/// The default centre tile for a map view: the midpoint of the map's inclusive
/// tile coordinate range `0..=width` × `0..=height` (`map.md` §1.2, §2.3).
pub fn default_view_center(schema: &Schema, map: &MapDocument) -> (i32, i32) {
    (
        map_width(map, schema).max(0) / 2,
        map_height(map, schema).max(0) / 2,
    )
}

/// Idle scroll offsets for a view centred on `center`:
/// `scroll_offset_x = -32 * cx + 32 * cy`,
/// `scroll_offset_y = -16 * cx - 16 * cy`
/// (`docs/rendering/map.md` §2.2, `Mapprotection.cpp:1206-1207`).
pub fn view_scroll_offset(center: (i32, i32)) -> (i32, i32) {
    let (cx, cy) = center;
    (-32 * cx + 32 * cy, -16 * cx - 16 * cy)
}

/// View-space top-left pixel of `tile` for a view centred on `center`:
/// `screen_x = sx + 32*x - 32*y + 278`,
/// `screen_y = sy + 16*x + 16*y + 134`
/// (`docs/rendering/map.md` §2.2, `TMainForm.cpp:1562-1563,1620-1622`).
pub fn tile_to_view(center: (i32, i32), tile: (i32, i32)) -> (i32, i32) {
    let (scroll_x, scroll_y) = view_scroll_offset(center);
    let (x, y) = tile;
    (
        scroll_x + (32 * x - 32 * y) + VIEW_ORIGIN_X,
        scroll_y + (16 * x + 16 * y) + VIEW_ORIGIN_Y,
    )
}

/// View-space top-left pixel of `tile` in `map`'s default view (centred on
/// [`default_view_center`]).
pub fn map_view_origin(schema: &Schema, map: &MapDocument, tile: (i32, i32)) -> (i32, i32) {
    tile_to_view(default_view_center(schema, map), tile)
}

/// Inverse of [`tile_to_view`]: the tile whose 64×32 diamond footprint
/// contains the view-space pixel `point` (`docs/rendering/map.md` §2.2).
///
/// A tile at `(x, y)` owns the diamond with centre at its tile origin
/// `+ (32, 16)` and vertices `(32,0)`, `(64,16)`, `(32,32)`, `(0,16)`; the
/// diamonds tile the plane. Boundary pixels are assigned to the tile with the
/// larger coordinate (the same rule as `floor(v + 0.5)` for the transformed
/// grid coordinates).
pub fn view_to_tile(center: (i32, i32), point: (i32, i32)) -> (i32, i32) {
    let (origin_x, origin_y) = tile_to_view(center, (0, 0));
    let x = i64::from(point.0) - i64::from(origin_x);
    let y = i64::from(point.1) - i64::from(origin_y);
    // u = 32*(x - y), v = 16*(x + y), so
    // x = (u + 2*v) / 64 and y = (2*v - u) / 64 after shifting to the tile
    // diamond centres (-32, -16).
    let x_num = x + 2 * y - 64;
    let y_num = 2 * y - x;
    let tile_x = (x_num + 32).div_euclid(64);
    let tile_y = (y_num + 32).div_euclid(64);
    (tile_x as i32, tile_y as i32)
}

/// Whether view-space `point` lies in the diamond footprint of `tile`
/// (`docs/rendering/map.md` §2.2).
pub fn tile_diamond_contains(center: (i32, i32), tile: (i32, i32), point: (i32, i32)) -> bool {
    let (left, top) = tile_to_view(center, tile);
    let dx = (i64::from(point.0) - i64::from(left) - 32).abs();
    let dy = (i64::from(point.1) - i64::from(top) - 16).abs();
    dx + 2 * dy <= 32
}
