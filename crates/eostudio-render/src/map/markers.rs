//! Editor marker sprites for NPC and item spawns.
//!
//! A single spawn draws at full scale using the game's real anchor: the NPC's
//! standing frame (`npc_sprites`) or the item's ground graphic
//! (`ground_item_sprites`). A stack of two or more visible spawns on one tile
//! is fanned out in a tight ring around the tile centre. Group members are
//! cropped to their visible pixels and scaled down (never up) to a group box
//! chosen from the stack size, using nearest-neighbour sampling at simple
//! ratios so pixel art stays crisp (`docs/rendering/map.md` §2.2, §3.10;
//! `docs/rendering/actors.md` §1.2; `docs/rendering/effects.md` §1.3).
//!
//! The scaled group bitmaps are supplied through [`BitmapSource::fitted_marker`]
//! under reserved synthetic resource ids in [`EDITOR_MARKER_GFX`].

use crate::types::{BitmapRef, BitmapSource, Blend, Rgba8, Sprite};

use super::EDITOR_MARKER_GFX;
use super::projection::{TILE_HEIGHT, TILE_WIDTH};

/// First synthetic resource id used for fitted entity-marker bitmaps inside
/// [`EDITOR_MARKER_GFX`].
pub const FITTED_MARKER_BASE: u32 = 10_000;

/// Maximum number of stack members drawn in one fanned group. Extra entries
/// stay in the map/activation list and a count badge is drawn instead.
pub const GROUP_VISIBLE_LIMIT: usize = 8;

/// Whether `reference` is a fitted entity-marker bitmap (gfx000 resource id at
/// or above [`FITTED_MARKER_BASE`]).
pub fn is_fitted_marker(reference: BitmapRef) -> bool {
    reference.gfx == EDITOR_MARKER_GFX && reference.id >= FITTED_MARKER_BASE
}

/// Maximum square box for one fanned group member, in pixels. Groups of two to
/// four use about 70% of a tile width; larger groups use a tighter box so the
/// extra members still fit in the ring without heavy overlap.
pub fn marker_group_box(count: usize) -> (u32, u32) {
    let side = match count {
        0 | 1 => return (TILE_WIDTH as u32, TILE_HEIGHT as u32),
        2..=4 => 45,
        5 | 6 => 36,
        7 => 30,
        _ => 28,
    };
    (side, side)
}

/// Tight fan offsets around one tile's centre, clockwise from the top, for
/// each visible group size.
fn ring_offsets(count: usize) -> &'static [(i32, i32)] {
    match count {
        2 => &[(0, -28), (0, 28)],
        3 => &[(0, -30), (29, 15), (-29, 15)],
        4 => &[(0, -30), (45, 0), (0, 30), (-45, 0)],
        5 => &[(0, -38), (42, -12), (26, 31), (-26, 31), (-42, -12)],
        6 => &[
            (0, -40),
            (38, -20),
            (38, 20),
            (0, 40),
            (-38, 20),
            (-38, -20),
        ],
        7 => &[
            (0, -44),
            (36, -27),
            (45, 10),
            (20, 40),
            (-20, 40),
            (-45, 10),
            (-36, -27),
        ],
        8 => &[
            (0, -40),
            (33, -28),
            (46, 0),
            (33, 28),
            (0, 40),
            (-33, 28),
            (-46, 0),
            (-33, -28),
        ],
        _ => &[(0, 0)],
    }
}

/// Deterministic tight fan offset for entry `index` of `count` stacked entries
/// on one tile, relative to the tile diamond's centre. Entries beyond
/// [`GROUP_VISIBLE_LIMIT`] are not drawn (they collapse to the centre offset).
pub fn stack_offset(index: usize, count: usize) -> (i32, i32) {
    if count <= 1 || index >= count || index >= GROUP_VISIBLE_LIMIT {
        return (0, 0);
    }
    let visible = count.min(GROUP_VISIBLE_LIMIT);
    let offsets = ring_offsets(visible);
    offsets.get(index).copied().unwrap_or((0, 0))
}

/// All stack offsets for `count` entries, in deterministic index order.
pub fn stack_offsets(count: usize) -> Vec<(i32, i32)> {
    (0..count).map(|index| stack_offset(index, count)).collect()
}

/// Target dimensions preserving `src_w × src_h`'s aspect ratio and fitting
/// inside `max_w × max_h` without ever scaling up. Small images keep their
/// natural dimensions; larger images are downscaled by a simple fraction
/// (small denominator) so nearest-neighbour sampling stays crisp.
pub fn fit_within(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 || max_w == 0 || max_h == 0 {
        return (0, 0);
    }
    if src_w <= max_w && src_h <= max_h {
        return (src_w, src_h);
    }
    // Largest p/q (q <= 8) whose dimensions still fit the box.
    let mut best = (0u32, 1u32);
    for q in 2..=8u32 {
        for p in 1..q {
            let fits = u64::from(src_w) * u64::from(p) <= u64::from(max_w) * u64::from(q)
                && u64::from(src_h) * u64::from(p) <= u64::from(max_h) * u64::from(q);
            if fits && u64::from(p) * u64::from(best.1) > u64::from(best.0) * u64::from(q) {
                best = (p, q);
            }
        }
    }
    if best.0 > 0 {
        let w = (u64::from(src_w) * u64::from(best.0) / u64::from(best.1)).max(1) as u32;
        let h = (u64::from(src_h) * u64::from(best.0) / u64::from(best.1)).max(1) as u32;
        return (w.min(max_w), h.min(max_h));
    }
    // Very large sources: fall back to an integer divisor (1/9, 1/10, ...).
    let mut divisor = 9u32;
    loop {
        let w = (src_w / divisor).max(1);
        let h = (src_h / divisor).max(1);
        if w <= max_w && h <= max_h {
            return (w, h);
        }
        divisor = divisor.saturating_add(1);
        if divisor > 1024 {
            return (max_w.min(src_w).max(1), max_h.min(src_h).max(1));
        }
    }
}

/// Nearest-neighbour rescale of an RGBA image to `width × height`.
pub fn scale_nearest(image: &Rgba8, width: u32, height: u32) -> Rgba8 {
    if width == 0 || height == 0 {
        return Rgba8::filled(width, height, [0, 0, 0, 255]);
    }
    let mut out = Rgba8::filled(width, height, [0, 0, 0, 255]);
    let src_w = image.width.max(1);
    let src_h = image.height.max(1);
    for y in 0..height {
        let sy = (u64::from(y) * u64::from(src_h) / u64::from(height)) as u32;
        for x in 0..width {
            let sx = (u64::from(x) * u64::from(src_w) / u64::from(width)) as u32;
            if let Some(pixel) = image.pixel(sx.min(src_w - 1), sy.min(src_h - 1)) {
                out.set_pixel(x, y, [pixel[0], pixel[1], pixel[2], 255]);
            }
        }
    }
    out
}

/// Crops away pure-black/transparent padding, then scales the visible pixels
/// down to fit `max_w × max_h` preserving aspect (never upscaling). Returns
/// `None` when the source has no visible pixels.
pub fn fitted_marker_image(image: &Rgba8, max_w: u32, max_h: u32) -> Option<Rgba8> {
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0;
    let mut max_y = 0;
    let mut any = false;
    for y in 0..image.height {
        for x in 0..image.width {
            let at = ((y * image.width + x) * 4) as usize;
            let Some(pixel) = image.pixels.get(at..at + 4) else {
                continue;
            };
            if pixel[3] == 0 || (pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0) {
                continue;
            }
            any = true;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if !any || max_x < min_x || max_y < min_y {
        return None;
    }
    let width = max_x - min_x + 1;
    let height = max_y - min_y + 1;
    let mut cropped = Rgba8::filled(width, height, [0, 0, 0, 255]);
    for y in 0..height {
        for x in 0..width {
            if let Some(pixel) = image.pixel(min_x + x, min_y + y) {
                cropped.set_pixel(x, y, [pixel[0], pixel[1], pixel[2], 255]);
            }
        }
    }
    let (target_w, target_h) = fit_within(width, height, max_w, max_h);
    if target_w == 0 || target_h == 0 {
        return None;
    }
    if target_w == width && target_h == height {
        return Some(cropped);
    }
    Some(scale_nearest(&cropped, target_w, target_h))
}

/// A marker sprite for the fitted `src` bitmap, centred on its tile diamond
/// whose top-left view-space origin is `tile_origin`. Kept for callers that
/// want a tile-sized preview bitmap; placed spawn markers use
/// [`group_marker_sprite`] instead.
pub fn marker_sprite(
    source: &dyn BitmapSource,
    src: BitmapRef,
    flip_x: bool,
    tile_origin: (i32, i32),
    blend: Blend,
) -> Option<Sprite> {
    let fitted = source.fitted_marker(src, TILE_WIDTH as u32, TILE_HEIGHT as u32)?;
    let (width, height) = source.size(fitted)?;
    let width = i32::try_from(width).unwrap_or(i32::MAX);
    let height = i32::try_from(height).unwrap_or(i32::MAX);
    let dst = (
        tile_origin.0 + (TILE_WIDTH - width) / 2,
        tile_origin.1 + (TILE_HEIGHT - height) / 2,
    );
    Some(Sprite {
        src: fitted,
        src_rect: None,
        dst,
        flip_x,
        blend,
    })
}

/// Places one spawn marker on the tile whose top-left view-space origin is
/// `tile_origin`.
///
/// For a single entry (`count <= 1`) the natural game sprite is returned
/// unchanged, preserving the real renderer's anchor and full scale. For a
/// group the members are cropped/scaled to a common group box and centred on
/// their tight fan offset around the tile centre. `alpha` applies the preview
/// blend when set.
pub fn group_marker_sprite(
    source: &dyn BitmapSource,
    natural: &Sprite,
    tile_origin: (i32, i32),
    index: usize,
    count: usize,
    alpha: Option<u8>,
) -> Option<Sprite> {
    if count <= 1 {
        let mut sprite = *natural;
        if let Some(alpha) = alpha {
            sprite.blend = super::preview_blend(sprite.blend, alpha);
        }
        return Some(sprite);
    }
    if index >= count || index >= GROUP_VISIBLE_LIMIT {
        return None;
    }
    let (box_w, box_h) = marker_group_box(count);
    let fitted = source.fitted_marker(natural.src, box_w, box_h)?;
    let (fit_w, fit_h) = source.size(fitted)?;
    let fit_w = i32::try_from(fit_w).ok()?;
    let fit_h = i32::try_from(fit_h).ok()?;
    let offset = stack_offset(index, count);
    let center_x = tile_origin
        .0
        .saturating_add(TILE_WIDTH / 2)
        .saturating_add(offset.0);
    let center_y = tile_origin
        .1
        .saturating_add(TILE_HEIGHT / 2)
        .saturating_add(offset.1);
    let mut blend = natural.blend;
    if let Some(alpha) = alpha {
        blend = super::preview_blend(blend, alpha);
    }
    Some(Sprite {
        src: fitted,
        src_rect: None,
        dst: (center_x - fit_w / 2, center_y - fit_h / 2),
        flip_x: natural.flip_x,
        blend,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_within_never_upscales_and_downscales_with_simple_ratios() {
        assert_eq!(fit_within(20, 40, 64, 32), (16, 32));
        assert_eq!(fit_within(24, 24, 64, 32), (24, 24));
        assert_eq!(fit_within(70, 90, 45, 45), (35, 45));
        assert_eq!(fit_within(34, 64, 45, 45), (22, 42));
        assert_eq!(fit_within(0, 10, 64, 32), (0, 0));
    }

    #[test]
    fn fitted_marker_crops_padding_without_upscaling_small_sprites() {
        let mut image = Rgba8::filled(10, 10, [0, 0, 0, 255]);
        // A 2x4 visible strip inside padding.
        for y in 3..7 {
            for x in 4..6 {
                image.set_pixel(x, y, [255, 0, 0, 255]);
            }
        }
        let fitted = fitted_marker_image(&image, 64, 32).expect("fitted");
        assert_eq!((fitted.width, fitted.height), (2, 4));
        assert_eq!(fitted.pixel(0, 0), Some([255, 0, 0, 255]));

        let large = Rgba8::filled(90, 90, [255, 0, 0, 255]);
        let fitted = fitted_marker_image(&large, 45, 45).expect("fitted");
        assert_eq!((fitted.width, fitted.height), (45, 45));
    }

    #[test]
    fn stack_offsets_are_tight_deterministic_and_unique() {
        for count in 1..=GROUP_VISIBLE_LIMIT {
            let offsets = stack_offsets(count);
            assert_eq!(offsets.len(), count);
            let unique: std::collections::HashSet<_> = offsets.iter().copied().collect();
            assert_eq!(unique.len(), count, "count {count}: {offsets:?}");
            for (index, &(x, y)) in offsets.iter().enumerate() {
                assert_eq!(stack_offset(index, count), (x, y));
                assert!(
                    i64::from(x).pow(2) + i64::from(y).pow(2) <= 52 * 52,
                    "count {count} offset {index} too far: ({x}, {y})"
                );
                if count > 1 {
                    assert_ne!((x, y), (0, 0), "count {count} offset {index}");
                }
            }
        }
    }
}
