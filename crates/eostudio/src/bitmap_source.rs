//! App bitmap source for the renderer (M4 A9).
//!
//! `AppBitmapSource` implements [`eostudio_render::BitmapSource`] over a
//! project's `gfx/` store. PNG reads and decodes happen on a small worker pool
//! (reusing the project path layout and `eostudio-egf` PNG decoder from the
//! thumbnail service); decoded images are kept in a byte-budgeted LRU cache.
//! `BitmapSource` is synchronous because scene builders need bitmap sizes for
//! anchoring, so a cache miss queues the decode on a worker and waits for its
//! result rather than decoding PNGs on the UI thread itself.
//!
//! Synthetic bitmaps for the editor overlay markers use the renderer's
//! reserved library number `gfx = 0` (`EDITOR_MARKER_GFX`) and are drawn from
//! primitives in code: simple original 32x16 diamond icons for warps, signs,
//! chests and NPC spawns, plus a 64x32 destination-tile highlight ring.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::thread::{self, JoinHandle};

use eostudio_core::project::{Fs, SeenContentTracker};
use eostudio_core::schema::{GraphicLayerDef, Schema};
use eostudio_egf::png::decode_png;
use eostudio_render::map::{
    BLANK_PREVIEW_MARKER, EDITOR_MARKER_GFX, FITTED_MARKER_BASE, SPEC_MARKER_BASE,
    STACK_BADGE_BASE, WALKABILITY_BLOCKED_MARKER, WALKABILITY_NPCS_BLOCKED_MARKER,
    WALKABILITY_UNREACHABLE_MARKER, WARP_FILL_LOCAL_MARKER, WARP_FILL_OTHER_MARKER,
    WARP_HIGHLIGHT_LOCAL_COLOR, WARP_HIGHLIGHT_OTHER_COLOR, WARP_HIGHLIGHT_OUTLINE_MARKER,
    WARP_INVALID_COLOR, WARP_INVALID_MARKER, WARP_LANDING_OUTLINE_MARKER, WARP_LOCAL_COLOR,
    WARP_LOCAL_MARKER, WARP_OTHER_COLOR, WARP_OTHER_MARKER,
};
use eostudio_render::types::{CHARACTER_CELL_GFX, ComposeCache, ComposeLayer};
use eostudio_render::{BitmapRef, BitmapSource, Rgba8};

/// Default decoded-image cache budget in bytes (128 MiB of RGBA pixels).
pub const DEFAULT_BITMAP_CACHE_BYTES: usize = 128 * 1024 * 1024;
/// Number of background PNG decode workers.
pub const DEFAULT_BITMAP_WORKERS: usize = 2;

/// Synthetic resource ids inside [`EDITOR_MARKER_GFX`]. The first four match
/// `EditorOverlayKind::marker_id` (`map::EditorOverlayKind`).
pub const MARKER_SIGN: u32 = 2;
/// Destination-tile highlight ring drawn by the map document (64x32).
pub const HIGHLIGHT_MARKER: u32 = 99;
/// Dynamic synthetic pictures start here (Client View labels, never fitted markers).
pub const CLIENT_OVERLAY_BASE: u32 = 1_000_000;

/// A source of synthetic editor marker bitmaps; no bitmap with `gfx == 0`
/// exists in a project graphics store.
#[cfg(test)]
pub fn synthetic_bitmap(r: BitmapRef) -> Option<Arc<Rgba8>> {
    synthetic_bitmap_with_schema(r, None)
}

fn synthetic_bitmap_with_schema(r: BitmapRef, map_schema: Option<&Schema>) -> Option<Arc<Rgba8>> {
    if r.gfx != EDITOR_MARKER_GFX {
        return None;
    }
    static BASE: OnceLock<HashMap<u32, Arc<Rgba8>>> = OnceLock::new();
    if let Some(image) = BASE
        .get_or_init(|| {
            let mut map = HashMap::new();
            if let Some(image) = marker_art(MARKER_SIGN) {
                map.insert(MARKER_SIGN, Arc::new(image));
            }
            map.insert(
                WARP_LOCAL_MARKER,
                Arc::new(diamond_marker_art(16, 8, WARP_LOCAL_COLOR)),
            );
            map.insert(
                WARP_OTHER_MARKER,
                Arc::new(diamond_marker_art(22, 10, WARP_OTHER_COLOR)),
            );
            map.insert(WARP_INVALID_MARKER, Arc::new(warp_invalid_art()));
            map.insert(
                WARP_LANDING_OUTLINE_MARKER,
                Arc::new(landing_outline_art(WARP_LOCAL_COLOR)),
            );
            map.insert(
                WARP_FILL_LOCAL_MARKER,
                Arc::new(warp_fill_art(WARP_HIGHLIGHT_LOCAL_COLOR)),
            );
            map.insert(
                WARP_FILL_OTHER_MARKER,
                Arc::new(warp_fill_art(WARP_HIGHLIGHT_OTHER_COLOR)),
            );
            map.insert(
                WARP_HIGHLIGHT_OUTLINE_MARKER,
                Arc::new(landing_outline_art([255, 224, 128])),
            );
            if let Some(highlight) = highlight_art() {
                map.insert(HIGHLIGHT_MARKER, Arc::new(highlight));
            }
            map.insert(BLANK_PREVIEW_MARKER, Arc::new(blank_tile_preview_art()));
            for count in 2..=999u32 {
                map.insert(STACK_BADGE_BASE + count, Arc::new(badge_art(count)));
            }
            for (id, color) in [
                (WALKABILITY_BLOCKED_MARKER, [0xd8, 0x3a, 0x3a]),
                (WALKABILITY_NPCS_BLOCKED_MARKER, [0xe6, 0xa0, 0x20]),
                (WALKABILITY_UNREACHABLE_MARKER, [0x3a, 0x78, 0xe0]),
            ] {
                map.insert(id, Arc::new(walkability_art(color)));
            }
            map
        })
        .get(&r.id)
    {
        return Some(image.clone());
    }
    if r.id >= SPEC_MARKER_BASE && r.id <= SPEC_MARKER_BASE + 255 {
        let spec = (r.id - SPEC_MARKER_BASE) as i32;
        return Some(Arc::new(spec_art(spec, map_schema)));
    }
    if r.id >= eostudio_render::map::ENTITY_MARKER_BASE
        && r.id <= eostudio_render::map::ENTITY_MARKER_BASE + 255
    {
        let index = (r.id - eostudio_render::map::ENTITY_MARKER_BASE) as usize;
        let schema = map_schema.cloned().or_else(|| {
            eostudio_core::schema::presets::load_table(
                eostudio_core::schema::presets::DEFAULT_PRESET,
                "maps",
            )
        })?;
        let layer = schema.map.as_ref()?.entity_layers.get(index)?;
        let color = layer
            .marker_color
            .as_deref()
            .and_then(parse_hex_rgb)
            .unwrap_or([0xe0, 0xa0, 0x30]);
        let glyph = layer
            .marker_glyph
            .as_deref()
            .filter(|text| !text.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                layer
                    .label
                    .chars()
                    .find(|ch| ch.is_ascii_alphanumeric())
                    .unwrap_or('?')
                    .to_string()
            });
        return Some(Arc::new(entity_marker_art(color, &glyph)));
    }
    None
}

/// Preview picture for one object marker, matching the marker drawn on the map.
pub(crate) fn entity_marker_image(color: &str, glyph: &str) -> Option<bevel::Image> {
    let color = parse_hex_rgb(color).unwrap_or([0xe0, 0xa0, 0x30]);
    let mut art = entity_marker_art(color, glyph);
    for pixel in art.pixels.as_chunks_mut::<4>().0 {
        if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
            pixel[3] = 0;
        }
    }
    bevel::Image::from_rgba(art.width, art.height, art.pixels).ok()
}

fn parse_hex_rgb(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some([
        u8::from_str_radix(&hex[0..2], 16).ok()?,
        u8::from_str_radix(&hex[2..4], 16).ok()?,
        u8::from_str_radix(&hex[4..6], 16).ok()?,
    ])
}

fn scale_rgba_nearest(source: &Rgba8, width: u32, height: u32) -> Rgba8 {
    let mut out = Rgba8::filled(width, height, [0, 0, 0, 255]);
    if source.width == 0 || source.height == 0 {
        return out;
    }
    for y in 0..height {
        let sy = (u64::from(y) * u64::from(source.height) / u64::from(height)) as u32;
        for x in 0..width {
            let sx = (u64::from(x) * u64::from(source.width) / u64::from(width)) as u32;
            if let Some(pixel) = source.pixel(sx, sy) {
                out.set_pixel(x, y, pixel);
            }
        }
    }
    out
}

/// A coloured diamond marker with the layer's letter, or a built-in map glyph
/// scaled to a marker-sized tile.
fn entity_marker_art(color: [u8; 3], glyph: &str) -> Rgba8 {
    if eostudio_render::map::is_builtin_symbol(glyph) {
        let source = eostudio_render::map::symbol_bitmap(color, glyph);
        return scale_rgba_nearest(&source, 32, 16);
    }
    let glyph = glyph.chars().next().unwrap_or('?');
    let mut image = Rgba8::filled(24, 20, [0, 0, 0, 255]);
    for y in 0..20i32 {
        for x in 0..24i32 {
            let dx = ((2 * x + 1) - 24).abs();
            let dy = ((2 * y + 1) - 20).abs();
            let metric = dx + 3 * dy;
            if metric > 42 {
                continue;
            }
            let pixel = if metric >= 35 {
                [
                    color[0].saturating_sub(60),
                    color[1].saturating_sub(60),
                    color[2].saturating_sub(60),
                ]
            } else {
                color
            };
            image.set_pixel(x as u32, y as u32, [pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    let rows = glyph_rows(glyph);
    for (row_index, row) in rows.iter().enumerate() {
        for (col_index, bit) in row.bytes().enumerate() {
            if bit != b'1' {
                continue;
            }
            for sy in 0..2 {
                for sx in 0..2 {
                    let x = 9 + col_index as i32 * 2 + sx;
                    let y = 4 + row_index as i32 * 2 + sy;
                    if (0..24).contains(&x) && (0..20).contains(&y) {
                        image.set_pixel(x as u32, y as u32, [255, 255, 255, 255]);
                    }
                }
            }
        }
    }
    image
}

/// 64x32 isometric tile diamond filled with one overlay colour (drawn with an
/// alpha blend).
fn warp_fill_art(color: [u8; 3]) -> Rgba8 {
    let mut image = Rgba8::filled(64, 32, [0, 0, 0, 255]);
    for y in 0..32i32 {
        for x in 0..64i32 {
            let dx = ((2 * x + 1) - 64).abs();
            let dy = ((2 * y + 1) - 32).abs();
            if dx + 2 * dy <= 64 {
                image.set_pixel(x as u32, y as u32, [color[0], color[1], color[2], 255]);
            }
        }
    }
    image
}

/// 64x32 isometric tile outline: one-pixel dark outer edge and a one-pixel
/// colour line inside it (transparent black elsewhere, drawn keyed).
fn landing_outline_art(color: [u8; 3]) -> Rgba8 {
    let dark = [24u8, 24, 34];
    let inside = |x: i32, y: i32| -> bool {
        if !(0..64).contains(&x) || !(0..32).contains(&y) {
            return false;
        }
        let dx = ((2 * x + 1) - 64).abs();
        let dy = ((2 * y + 1) - 32).abs();
        dx + 2 * dy <= 64
    };
    let mut dark_mask = [[false; 64]; 32];
    for y in 0..32i32 {
        for x in 0..64i32 {
            if inside(x, y)
                && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .into_iter()
                    .any(|(dx, dy)| !inside(x + dx, y + dy))
            {
                dark_mask[y as usize][x as usize] = true;
            }
        }
    }
    let mut image = Rgba8::filled(64, 32, [0, 0, 0, 255]);
    for y in 0..32i32 {
        for x in 0..64i32 {
            if !inside(x, y) {
                continue;
            }
            if dark_mask[y as usize][x as usize] {
                image.set_pixel(x as u32, y as u32, [dark[0], dark[1], dark[2], 255]);
            } else if [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .into_iter()
                .any(|(dx, dy)| {
                    let nx = x + dx;
                    let ny = y + dy;
                    (0..64).contains(&nx)
                        && (0..32).contains(&ny)
                        && dark_mask[ny as usize][nx as usize]
                })
            {
                image.set_pixel(x as u32, y as u32, [color[0], color[1], color[2], 255]);
            }
        }
    }
    image
}

const WARP_MARKER_OUTLINE: [u8; 3] = [24, 24, 34];

fn diamond_inside(x: i32, y: i32, width: i32, height: i32) -> bool {
    if !(0..width).contains(&x) || !(0..height).contains(&y) {
        return false;
    }
    let dx = ((2 * x + 1) - width).abs();
    let dy = ((2 * y + 1) - height).abs();
    dx * height + dy * width <= width * height
}

fn diamond_marker_art(width: u32, height: u32, fill: [u8; 3]) -> Rgba8 {
    let w = width as i32;
    let h = height as i32;
    let mut image = Rgba8::filled(width, height, [0, 0, 0, 255]);
    for y in 0..h {
        for x in 0..w {
            if !diamond_inside(x, y, w, h) {
                continue;
            }
            let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .into_iter()
                .any(|(dx, dy)| !diamond_inside(x + dx, y + dy, w, h));
            let pixel = if edge { WARP_MARKER_OUTLINE } else { fill };
            image.set_pixel(x as u32, y as u32, [pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    image
}

/// Grey diamond with a question mark for a warp without a valid destination.
fn warp_invalid_art() -> Rgba8 {
    const CLEAR: [u8; 4] = [0, 0, 0, 255];
    let fill = WARP_INVALID_COLOR;
    let mut image = Rgba8::filled(32, 16, CLEAR);
    for y in 0..16i32 {
        for x in 0..32i32 {
            if !diamond_inside(x, y, 32, 16) {
                continue;
            }
            let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .into_iter()
                .any(|(dx, dy)| !diamond_inside(x + dx, y + dy, 32, 16));
            let pixel = if edge { WARP_MARKER_OUTLINE } else { fill };
            image.set_pixel(x as u32, y as u32, [pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    draw_glyph(&mut image, '?', 16, 8, [255, 255, 255, 255]);
    image
}

fn marker_art(id: u32) -> Option<Rgba8> {
    const CLEAR: [u8; 4] = [0, 0, 0, 255];
    let (fill, edge, detail) = match id {
        MARKER_SIGN => (
            [0xd8, 0xb0, 0x58, 255],
            [0x7a, 0x4f, 0x18, 255],
            [0xff, 0xf3, 0xbf, 255],
        ),
        _ => return None,
    };
    let mut image = Rgba8::filled(32, 16, CLEAR);
    for y in 0..16 {
        for x in 0..32 {
            // Diamond footprint matching the 32x16 header art.
            let dx = ((2 * x as i32 + 1) - 32).abs();
            let dy = ((2 * y as i32 + 1) - 16).abs();
            if dx * 16 + dy * 32 > 512 {
                continue;
            }
            let inner = dx * 16 + dy * 32 <= 512 - 90;
            image.set_pixel(x, y, if inner { fill } else { edge });
        }
    }
    if id == MARKER_SIGN {
        // A small signboard on a post, kept fully inside the diamond.
        for y in 5..=9 {
            for x in 10..=21 {
                let border = x == 10 || x == 21 || y == 5 || y == 9;
                let text_line = (y == 6 || y == 7) && (12..=19).contains(&x);
                let color = if border || text_line { edge } else { detail };
                image.set_pixel(x, y, color);
            }
        }
        for y in 10..=13 {
            image.set_pixel(15, y, edge);
            image.set_pixel(16, y, edge);
        }
        image.set_pixel(14, 13, edge);
        image.set_pixel(17, 13, edge);
    }
    Some(image)
}

/// 5x7 bitmap font rows for the uppercase letters, digits and symbols used by
/// the specs glyphs and count badges.
fn glyph_rows(ch: char) -> [&'static str; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [
            "01110", "10001", "10011", "10101", "11001", "10001", "01110",
        ],
        '1' => [
            "00100", "01100", "00100", "00100", "00100", "00100", "01110",
        ],
        '2' => [
            "01110", "10001", "00001", "00010", "00100", "01000", "11111",
        ],
        '3' => [
            "11110", "00001", "00001", "01110", "00001", "00001", "11110",
        ],
        '4' => [
            "00010", "00110", "01010", "10010", "11111", "00010", "00010",
        ],
        '5' => [
            "11111", "10000", "11110", "00001", "00001", "10001", "01110",
        ],
        '6' => [
            "00110", "01000", "10000", "11110", "10001", "10001", "01110",
        ],
        '7' => [
            "11111", "00001", "00010", "00100", "01000", "01000", "01000",
        ],
        '8' => [
            "01110", "10001", "10001", "01110", "10001", "10001", "01110",
        ],
        '9' => [
            "01110", "10001", "10001", "01111", "00001", "00010", "01100",
        ],
        'A' => [
            "01110", "10001", "10001", "11111", "10001", "10001", "10001",
        ],
        'B' => [
            "11110", "10001", "10001", "11110", "10001", "10001", "11110",
        ],
        'C' => [
            "01110", "10001", "10000", "10000", "10000", "10001", "01110",
        ],
        'D' => [
            "11110", "10001", "10001", "10001", "10001", "10001", "11110",
        ],
        'E' => [
            "11111", "10000", "10000", "11110", "10000", "10000", "11111",
        ],
        'F' => [
            "11111", "10000", "10000", "11110", "10000", "10000", "10000",
        ],
        'G' => [
            "01110", "10001", "10000", "10111", "10001", "10001", "01110",
        ],
        'H' => [
            "10001", "10001", "10001", "11111", "10001", "10001", "10001",
        ],
        'I' => [
            "01110", "00100", "00100", "00100", "00100", "00100", "01110",
        ],
        'J' => [
            "00111", "00010", "00010", "00010", "00010", "10010", "01100",
        ],
        'K' => [
            "10001", "10010", "10100", "11000", "10100", "10010", "10001",
        ],
        'L' => [
            "10000", "10000", "10000", "10000", "10000", "10000", "11111",
        ],
        'M' => [
            "10001", "11011", "10101", "10101", "10001", "10001", "10001",
        ],
        'N' => [
            "10001", "11001", "10101", "10011", "10001", "10001", "10001",
        ],
        'O' => [
            "01110", "10001", "10001", "10001", "10001", "10001", "01110",
        ],
        'P' => [
            "11110", "10001", "10001", "11110", "10000", "10000", "10000",
        ],
        'Q' => [
            "01110", "10001", "10001", "10001", "10101", "10010", "01101",
        ],
        'R' => [
            "11110", "10001", "10001", "11110", "10100", "10010", "10001",
        ],
        'S' => [
            "01111", "10000", "10000", "01110", "00001", "00001", "11110",
        ],
        'T' => [
            "11111", "00100", "00100", "00100", "00100", "00100", "00100",
        ],
        'U' => [
            "10001", "10001", "10001", "10001", "10001", "10001", "01110",
        ],
        'V' => [
            "10001", "10001", "10001", "10001", "10001", "01010", "00100",
        ],
        'W' => [
            "10001", "10001", "10001", "10101", "10101", "11011", "10001",
        ],
        'X' => [
            "10001", "10001", "01010", "00100", "01010", "10001", "10001",
        ],
        'Y' => [
            "10001", "10001", "01010", "00100", "00100", "00100", "00100",
        ],
        'Z' => [
            "11111", "00001", "00010", "00100", "01000", "10000", "11111",
        ],
        '#' => [
            "01010", "01010", "11111", "01010", "11111", "01010", "01010",
        ],
        '?' => [
            "01110", "10001", "00001", "00010", "00100", "00000", "00100",
        ],
        '!' => [
            "00100", "00100", "00100", "00100", "00100", "00000", "00100",
        ],
        '^' => [
            "00100", "01110", "10101", "00100", "00100", "00100", "00100",
        ],
        '~' => [
            "00000", "00000", "01000", "10101", "00010", "00000", "00000",
        ],
        _ => [
            "00000", "00000", "00000", "00000", "00000", "00000", "00000",
        ],
    }
}

fn draw_glyph(image: &mut Rgba8, ch: char, center_x: i32, center_y: i32, color: [u8; 4]) {
    let rows = glyph_rows(ch);
    let left = center_x - 2;
    let top = center_y - 3;
    for (row_index, row) in rows.iter().enumerate() {
        for (col_index, bit) in row.bytes().enumerate() {
            if bit != b'1' {
                continue;
            }
            let x = left + col_index as i32;
            let y = top + row_index as i32;
            if x >= 0 && y >= 0 && (x as u32) < image.width && (y as u32) < image.height {
                image.set_pixel(x as u32, y as u32, color);
            }
        }
    }
}

fn spec_art(spec: i32, map_schema: Option<&Schema>) -> Rgba8 {
    let default_schema;
    let schema = match map_schema {
        Some(schema) => Some(schema),
        None => {
            default_schema = eostudio_core::schema::presets::load_table(
                eostudio_core::schema::presets::DEFAULT_PRESET,
                "maps",
            );
            default_schema.as_ref()
        }
    };
    match schema {
        Some(schema) => eostudio_render::map::spec_bitmap(schema, spec),
        None => Rgba8::filled(64, 32, [0, 0, 0, 255]),
    }
}

fn badge_art(count: u32) -> Rgba8 {
    let mut image = Rgba8::filled(22, 14, [0, 0, 0, 255]);
    for y in 0..14i32 {
        for x in 0..22i32 {
            let corner = !(1..21).contains(&x) && !(1..13).contains(&y);
            if corner {
                continue;
            }
            let border = !(2..20).contains(&x) || !(1..13).contains(&y);
            let color = if border {
                [255, 232, 176, 255]
            } else {
                [188, 54, 46, 255]
            };
            image.set_pixel(x as u32, y as u32, color);
        }
    }
    let text = count.to_string();
    let chars: Vec<char> = text.chars().take(3).collect();
    let width = (chars.len() as i32 * 6 - 1).max(0);
    let left = (22 - width) / 2;
    for (index, ch) in chars.iter().enumerate() {
        draw_glyph(
            &mut image,
            *ch,
            left + 2 + index as i32 * 6,
            7,
            [255, 255, 255, 255],
        );
    }
    image
}

/// 64x32 isometric tile diamond tint used by the walkability overlay.
/// Pixels outside the diamond stay pure black (the editor marker colour key).
fn walkability_art(color: [u8; 3]) -> Rgba8 {
    let mut image = Rgba8::filled(64, 32, [0, 0, 0, 255]);
    let rim = [
        color[0].saturating_sub(24),
        color[1].saturating_sub(24),
        color[2].saturating_sub(24),
    ];
    for y in 0..32i32 {
        for x in 0..64i32 {
            let dx = ((2 * x + 1) - 64).abs();
            let dy = ((2 * y + 1) - 32).abs();
            let metric = dx + 2 * dy;
            if metric > 64 {
                continue;
            }
            let pixel = if metric >= 60 { rim } else { color };
            image.set_pixel(x as u32, y as u32, [pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    image
}

/// 64x32 isometric tile diamond filled with the map background (clear)
/// colour, used only by the editor's blank Ground hover preview.
fn blank_tile_preview_art() -> Rgba8 {
    let background = eostudio_render::CLIENT_CLEAR;
    let mut image = Rgba8::filled(64, 32, [0, 0, 0, 255]);
    for y in 0..32i32 {
        for x in 0..64i32 {
            let dx = ((2 * x + 1) - 64).abs();
            let dy = ((2 * y + 1) - 32).abs();
            if dx + 2 * dy <= 64 {
                image.set_pixel(
                    x as u32,
                    y as u32,
                    [background[0], background[1], background[2], 255],
                );
            }
        }
    }
    image
}

fn highlight_art() -> Option<Rgba8> {
    let mut image = Rgba8::filled(64, 32, [0, 0, 0, 255]);
    for y in 0..32 {
        for x in 0..64 {
            let dx = ((2 * x as i32 + 1) - 64).abs();
            let dy = ((2 * y as i32 + 1) - 32).abs();
            let metric = dx * 32 + dy * 64;
            if metric > 2048 {
                continue;
            }
            if metric >= 2048 - 260 {
                image.set_pixel(x, y, [0xff, 0xe0, 0x40, 255]);
            } else if metric >= 2048 - 330 {
                image.set_pixel(x, y, [0xff, 0xff, 0xff, 255]);
            }
        }
    }
    Some(image)
}

struct CacheEntry {
    image: Option<Arc<Rgba8>>,
    bytes: usize,
    seq: u64,
}

struct Cache {
    entries: HashMap<BitmapRef, CacheEntry>,
    order: BTreeMap<u64, BitmapRef>,
    next_seq: u64,
    total_bytes: usize,
    budget_bytes: usize,
}

impl Cache {
    fn new(budget_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: BTreeMap::new(),
            next_seq: 0,
            total_bytes: 0,
            budget_bytes,
        }
    }

    fn touch(&mut self, key: &BitmapRef) {
        let Some(entry) = self.entries.get_mut(key) else {
            return;
        };
        let old_seq = entry.seq;
        self.order.remove(&old_seq);
        self.next_seq = self.next_seq.wrapping_add(1);
        entry.seq = self.next_seq;
        self.order.insert(entry.seq, *key);
    }

    fn get(&mut self, key: &BitmapRef) -> Option<Option<Arc<Rgba8>>> {
        let image = self.entries.get(key)?.image.clone();
        self.touch(key);
        Some(image)
    }

    fn remove(&mut self, key: BitmapRef) {
        if let Some(old) = self.entries.remove(&key) {
            self.order.remove(&old.seq);
            self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
        }
    }

    fn insert(&mut self, key: BitmapRef, image: Option<Arc<Rgba8>>) {
        if let Some(old) = self.entries.remove(&key) {
            self.order.remove(&old.seq);
            self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
        }
        let bytes = image.as_ref().map_or(0, |image| image.pixels.len());
        self.next_seq = self.next_seq.wrapping_add(1);
        let seq = self.next_seq;
        self.entries.insert(key, CacheEntry { image, bytes, seq });
        self.order.insert(seq, key);
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        while self.total_bytes > self.budget_bytes && self.entries.len() > 1 {
            let Some((&oldest_seq, &oldest_key)) = self.order.iter().next() else {
                break;
            };
            self.order.remove(&oldest_seq);
            if let Some(old) = self.entries.remove(&oldest_key) {
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
            }
        }
    }
}

struct State {
    cache: Cache,
    pending: HashSet<BitmapRef>,
    queue: VecDeque<BitmapRef>,
    shutdown: bool,
    generation: u64,
}

#[derive(Default)]
struct SyntheticImages {
    by_pixels: HashMap<(u32, u32, Vec<u8>), u32>,
    by_id: HashMap<u32, Arc<Rgba8>>,
    next: u32,
}

struct Shared {
    state: Mutex<State>,
    work_ready: Condvar,
    result_ready: Condvar,
    fs: Arc<dyn Fs>,
    root: String,
    /// Records PNG bytes actually decoded from disk so the file watcher can
    /// ignore timestamp-only events.
    content_tracker: Option<SeenContentTracker>,
    /// In-memory PNG bytes for unsaved graphics edits (M6 B); `Some(None)`
    /// means the bitmap is removed until saved or undone.
    overrides: Mutex<HashMap<BitmapRef, Option<Vec<u8>>>>,
    /// Live draft pixels while a paint stroke is in progress, shown by
    /// previews before the stroke is committed as one undoable command.
    drafts: Mutex<HashMap<BitmapRef, Arc<Rgba8>>>,
    /// The open project's map schema for schema-driven spec marker art and
    /// graphics previews.
    map_schema: Mutex<Option<Schema>>,
    /// Equipment-preview outfit shared by every preview in the open project.
    outfit: Mutex<crate::outfit::OutfitSettings>,
    /// Fitted entity-marker bitmaps: source frames cropped to their visible
    /// pixels and scaled down (never up) for fanned spawn groups.
    fitted: Mutex<FittedMarkers>,
    /// Bitmaps rendered in code at runtime (Client View labels), deduplicated
    /// by their pixels.
    synthetic: Mutex<SyntheticImages>,
    /// CPU-composed sprite cells (player/equipment sheets), cached by their
    /// layer list and current input images.
    composed: Mutex<ComposeCache>,
    /// Editable client drawing values shared by every preview.
    client_tables: Mutex<(Arc<eostudio_core::client_tables::ClientTables>, u64)>,
}

#[derive(Default)]
struct FittedMarkers {
    by_key: HashMap<(BitmapRef, u32, u32), BitmapRef>,
    by_id: HashMap<u32, Arc<Rgba8>>,
    next: u32,
}

struct Inner {
    shared: Arc<Shared>,
    workers: Mutex<Vec<JoinHandle<()>>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        {
            let mut state = lock(&self.shared.state);
            state.shutdown = true;
        }
        self.shared.work_ready.notify_all();
        self.shared.result_ready.notify_all();
        let handles: Vec<JoinHandle<()>> = self
            .workers
            .lock()
            .map(|mut workers| workers.drain(..).collect())
            .unwrap_or_default();
        for handle in handles {
            let _ = handle.join();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

fn decode_bytes(bytes: &[u8]) -> Option<Arc<Rgba8>> {
    let image = decode_png(bytes).ok()?;
    Some(Arc::new(Rgba8 {
        width: image.width,
        height: image.height,
        pixels: image.pixels,
    }))
}

fn decode_bitmap(shared: &Shared, r: BitmapRef) -> Option<Arc<Rgba8>> {
    let overridden = lock(&shared.overrides).get(&r).cloned();
    let bytes = match overridden {
        Some(Some(bytes)) => bytes,
        Some(None) => return None,
        None => {
            let file = format!("gfx{:03}", r.gfx);
            let relative = format!("{}/{file}/{}.png", eostudio_core::project::GFX_DIR, r.id);
            let path = if shared.root.is_empty() {
                relative.clone()
            } else {
                format!("{}/{relative}", shared.root)
            };
            let bytes = shared.fs.read(&path).ok()?;
            if let Some(tracker) = &shared.content_tracker {
                tracker.record(&relative, &bytes);
            }
            bytes
        }
    };
    decode_bytes(&bytes)
}

fn worker_loop(shared: Arc<Shared>) {
    loop {
        let r = {
            let mut state = lock(&shared.state);
            loop {
                if state.shutdown {
                    return;
                }
                if let Some(r) = state.queue.pop_front() {
                    if state.pending.contains(&r) {
                        break r;
                    }
                    continue;
                }
                state = shared
                    .work_ready
                    .wait(state)
                    .unwrap_or_else(|error| error.into_inner());
            }
        };
        let image = decode_bitmap(&shared, r);
        let mut state = lock(&shared.state);
        if state.shutdown {
            return;
        }
        if state.pending.remove(&r) {
            state.cache.insert(r, image);
            state.generation = state.generation.wrapping_add(1);
            shared.result_ready.notify_all();
        }
    }
}

/// The application's [`BitmapSource`]: project PNGs decoded on a worker pool
/// and held in an LRU cache, plus synthetic editor marker bitmaps.
#[derive(Clone)]
pub struct AppBitmapSource {
    inner: Arc<Inner>,
}

impl fmt::Debug for AppBitmapSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppBitmapSource")
            .field("cached", &self.cached_len())
            .field("cached_bytes", &self.cached_bytes())
            .finish()
    }
}

impl AppBitmapSource {
    /// Creates a source over `fs` rooted at `root` with the default cache
    /// budget and worker count.
    pub fn new(fs: Arc<dyn Fs>, root: impl Into<String>) -> Self {
        Self::with_config(fs, root, DEFAULT_BITMAP_CACHE_BYTES, DEFAULT_BITMAP_WORKERS)
    }

    /// Creates a source with an explicit cache byte budget and worker count.
    pub fn with_config(
        fs: Arc<dyn Fs>,
        root: impl Into<String>,
        budget_bytes: usize,
        workers: usize,
    ) -> Self {
        Self::with_config_and_tracker(fs, root, budget_bytes, workers, None)
    }

    /// Creates a source with a shared tracker for PNG content read from disk.
    pub fn with_content_tracker(
        fs: Arc<dyn Fs>,
        root: impl Into<String>,
        tracker: SeenContentTracker,
    ) -> Self {
        Self::with_config_and_tracker(
            fs,
            root,
            DEFAULT_BITMAP_CACHE_BYTES,
            DEFAULT_BITMAP_WORKERS,
            Some(tracker),
        )
    }

    fn with_config_and_tracker(
        fs: Arc<dyn Fs>,
        root: impl Into<String>,
        budget_bytes: usize,
        workers: usize,
        content_tracker: Option<SeenContentTracker>,
    ) -> Self {
        let root = root.into();
        let root = root.trim_end_matches(['/', '\\']).to_owned();
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                cache: Cache::new(budget_bytes.max(1)),
                pending: HashSet::new(),
                queue: VecDeque::new(),
                shutdown: false,
                generation: 0,
            }),
            work_ready: Condvar::new(),
            result_ready: Condvar::new(),
            fs,
            root,
            content_tracker,
            overrides: Mutex::new(HashMap::new()),
            drafts: Mutex::new(HashMap::new()),
            map_schema: Mutex::new(None),
            outfit: Mutex::new(crate::outfit::OutfitSettings::default()),
            fitted: Mutex::new(FittedMarkers::default()),
            synthetic: Mutex::new(SyntheticImages::default()),
            composed: Mutex::new(ComposeCache::new()),
            client_tables: Mutex::new((eostudio_core::client_tables::defaults_03x_shared(), 0)),
        });
        let mut handles = Vec::new();
        for index in 0..workers.max(1) {
            let worker_shared = shared.clone();
            if let Ok(handle) = thread::Builder::new()
                .name(format!("eo-bitmap-{index}"))
                .spawn(move || worker_loop(worker_shared))
            {
                handles.push(handle);
            }
        }
        Self {
            inner: Arc::new(Inner {
                shared,
                workers: Mutex::new(handles),
            }),
        }
    }

    /// Peeks at an already decoded bitmap without waiting for a worker.
    /// `None` means the bitmap is not ready yet; `Some(None)` means decoding
    /// failed earlier and is cached as absent.
    pub fn cached_pixels(&self, r: BitmapRef) -> Option<Option<Arc<Rgba8>>> {
        if r.gfx == CHARACTER_CELL_GFX {
            return Some(
                lock(&self.inner.shared.composed)
                    .pixels(r)
                    .map(Some)
                    .unwrap_or(None),
            );
        }
        if r.gfx == EDITOR_MARKER_GFX {
            if let Some(image) = lock(&self.inner.shared.synthetic).by_id.get(&r.id).cloned() {
                return Some(Some(image));
            }
            let schema = lock(&self.inner.shared.map_schema).clone();
            return Some(synthetic_bitmap_with_schema(r, schema.as_ref()));
        }
        if let Some(draft) = lock(&self.inner.shared.drafts).get(&r).cloned() {
            return Some(Some(draft));
        }
        lock(&self.inner.shared.state).cache.get(&r)
    }

    /// Waits until background bitmap decodes have finished (tests).
    #[cfg(test)]
    pub fn wait_idle(&self) {
        let shared = &self.inner.shared;
        let mut state = lock(&shared.state);
        while !state.pending.is_empty() && !state.shutdown {
            state = shared
                .result_ready
                .wait(state)
                .unwrap_or_else(|error| error.into_inner());
        }
    }

    /// Schedules background decoding for any of `refs` not already cached.
    pub fn prefetch(&self, refs: impl IntoIterator<Item = BitmapRef>) {
        if self.worker_count() == 0 {
            return;
        }
        let mut state = lock(&self.inner.shared.state);
        let mut queued = false;
        for r in refs {
            if r.gfx == EDITOR_MARKER_GFX
                || r.gfx == CHARACTER_CELL_GFX
                || state.cache.entries.contains_key(&r)
            {
                continue;
            }
            if state.pending.insert(r) {
                state.queue.push_back(r);
                queued = true;
            }
        }
        drop(state);
        if queued {
            self.inner.shared.work_ready.notify_all();
        }
    }

    /// Registers a picture rendered in code and returns a stable synthetic
    /// reference for it. Identical pictures share one reference.
    pub fn register_synthetic_bitmap(&self, image: &Rgba8) -> BitmapRef {
        let mut synthetic = lock(&self.inner.shared.synthetic);
        let key = (image.width, image.height, image.pixels.clone());
        if let Some(&id) = synthetic.by_pixels.get(&key) {
            return BitmapRef::new(EDITOR_MARKER_GFX, id);
        }
        let id = CLIENT_OVERLAY_BASE.saturating_add(synthetic.next);
        synthetic.next = synthetic.next.saturating_add(1);
        synthetic.by_pixels.insert(key, id);
        synthetic.by_id.insert(id, Arc::new(image.clone()));
        BitmapRef::new(EDITOR_MARKER_GFX, id)
    }

    /// The equipment-preview outfit of the open project.
    pub fn project_outfit(&self) -> crate::outfit::OutfitSettings {
        lock(&self.inner.shared.outfit).clone()
    }

    /// Replaces the equipment-preview outfit shown by item and Paint previews.
    pub fn set_project_outfit(&self, outfit: crate::outfit::OutfitSettings) {
        *lock(&self.inner.shared.outfit) = outfit;
    }

    /// Replaces the editable client drawing values shared by all previews.
    /// Returns whether anything changed.
    pub fn set_client_tables(&self, tables: &eostudio_core::client_tables::ClientTables) -> bool {
        let mut guard = lock(&self.inner.shared.client_tables);
        if *guard.0 == *tables {
            return false;
        }
        guard.0 = Arc::new(tables.clone());
        guard.1 = guard.1.wrapping_add(1);
        true
    }

    /// Generation of the drawing values; scene cache keys include it.
    pub fn client_tables_generation(&self) -> u64 {
        lock(&self.inner.shared.client_tables).1
    }

    /// Installs the project map schema used to render synthetic spec markers
    /// and schema-driven map previews.
    pub fn set_map_schema(&self, schema: Schema) {
        *lock(&self.inner.shared.map_schema) = Some(schema);
        let shared = &self.inner.shared;
        let mut state = lock(&shared.state);
        let stale: Vec<BitmapRef> = state
            .cache
            .entries
            .keys()
            .filter(|r| r.gfx == EDITOR_MARKER_GFX)
            .copied()
            .collect();
        for r in stale {
            state.cache.remove(r);
        }
        let mut fitted = lock(&self.inner.shared.fitted);
        fitted.by_key.clear();
        fitted.by_id.clear();
    }

    /// Whether `file` is used by any map graphic layer in the project schema.
    pub fn is_map_library(&self, file: &str) -> bool {
        lock(&self.inner.shared.map_schema)
            .as_ref()
            .and_then(|schema| eostudio_core::gfx_usage::library_map_layers(schema, file))
            .is_some()
    }

    /// The first map graphic layer definition using `file`, if any.
    pub fn map_layer_for_file(&self, file: &str) -> Option<GraphicLayerDef> {
        lock(&self.inner.shared.map_schema)
            .as_ref()
            .and_then(|schema| schema.map.as_ref())
            .and_then(|map| {
                map.graphic_layers
                    .iter()
                    .find(|layer| layer.gfx == file)
                    .cloned()
            })
    }

    fn worker_count(&self) -> usize {
        self.inner
            .workers
            .lock()
            .map(|workers| workers.len())
            .unwrap_or(0)
    }

    fn load(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        if r.gfx == CHARACTER_CELL_GFX {
            return lock(&self.inner.shared.composed).pixels(r);
        }
        if r.gfx == EDITOR_MARKER_GFX {
            if let Some(image) = lock(&self.inner.shared.synthetic).by_id.get(&r.id).cloned() {
                return Some(image);
            }
            if r.id >= FITTED_MARKER_BASE
                && let Some(image) = lock(&self.inner.shared.fitted).by_id.get(&r.id).cloned()
            {
                return Some(image);
            }
            let schema = lock(&self.inner.shared.map_schema).clone();
            return synthetic_bitmap_with_schema(r, schema.as_ref());
        }
        let shared = &self.inner.shared;
        if let Some(draft) = lock(&shared.drafts).get(&r).cloned() {
            return Some(draft);
        }
        let mut state = lock(&shared.state);
        if let Some(cached) = state.cache.get(&r) {
            return cached;
        }
        if self.worker_count() == 0 {
            // Thread spawn failed (or was disabled): decode in place rather than wait forever.
            drop(state);
            let image = decode_bitmap(shared, r);
            let mut state = lock(&shared.state);
            state.cache.insert(r, image.clone());
            return image;
        }
        if state.pending.insert(r) {
            state.queue.push_back(r);
            shared.work_ready.notify_one();
        }
        loop {
            if let Some(cached) = state.cache.get(&r) {
                return cached;
            }
            state = shared
                .result_ready
                .wait(state)
                .unwrap_or_else(|error| error.into_inner());
            if state.shutdown {
                return None;
            }
        }
    }

    /// Replaces the in-memory PNG bytes of one bitmap (a graphics edit that is
    /// not saved yet), invalidating cached and pending decodes. `None` marks
    /// the bitmap removed until saved or undone.
    pub fn set_png_bytes(&self, gfx_file: &str, resource_id: u32, png: Option<Vec<u8>>) {
        let Some(number) = eostudio_core::gfx_lib::library_number(gfx_file) else {
            return;
        };
        let Ok(gfx) = u16::try_from(number) else {
            return;
        };
        let r = BitmapRef::new(gfx, resource_id);
        lock(&self.inner.shared.overrides).insert(r, png);
        lock(&self.inner.shared.drafts).remove(&r);
        let shared = &self.inner.shared;
        let mut state = lock(&shared.state);
        state.cache.remove(r);
        state.pending.remove(&r);
        state.queue.retain(|queued| *queued != r);
        state.generation = state.generation.wrapping_add(1);
        let mut fitted = lock(&shared.fitted);
        fitted.by_key.clear();
        fitted.by_id.clear();
        shared.result_ready.notify_all();
    }

    /// Drops any unsaved PNG override for one bitmap and invalidates its
    /// cached decode so an external file reload reads the disk version again.
    pub fn clear_png_bytes(&self, gfx_file: &str, resource_id: u32) {
        let Some(number) = eostudio_core::gfx_lib::library_number(gfx_file) else {
            return;
        };
        let Ok(gfx) = u16::try_from(number) else {
            return;
        };
        let r = BitmapRef::new(gfx, resource_id);
        lock(&self.inner.shared.overrides).remove(&r);
        lock(&self.inner.shared.drafts).remove(&r);
        self.invalidate_bitmap_in_cache(r);
    }

    /// Shows draft pixels for one bitmap while a paint stroke is still being
    /// dragged, so previews update live before the stroke is committed.
    pub fn set_draft_image(&self, gfx_file: &str, resource_id: u32, image: Rgba8) {
        let Some(number) = eostudio_core::gfx_lib::library_number(gfx_file) else {
            return;
        };
        let Ok(gfx) = u16::try_from(number) else {
            return;
        };
        let r = BitmapRef::new(gfx, resource_id);
        lock(&self.inner.shared.drafts).insert(r, Arc::new(image));
        self.invalidate_bitmap_in_cache(r);
    }

    /// Removes the paint draft for one bitmap (cancelled or finished stroke).
    pub fn clear_draft_image(&self, gfx_file: &str, resource_id: u32) {
        let Some(number) = eostudio_core::gfx_lib::library_number(gfx_file) else {
            return;
        };
        let Ok(gfx) = u16::try_from(number) else {
            return;
        };
        let r = BitmapRef::new(gfx, resource_id);
        lock(&self.inner.shared.drafts).remove(&r);
        self.invalidate_bitmap_in_cache(r);
    }

    fn invalidate_bitmap_in_cache(&self, r: BitmapRef) {
        let shared = &self.inner.shared;
        let mut state = lock(&shared.state);
        state.cache.remove(r);
        state.pending.remove(&r);
        state.queue.retain(|queued| *queued != r);
        state.generation = state.generation.wrapping_add(1);
        let mut fitted = lock(&shared.fitted);
        fitted.by_key.clear();
        fitted.by_id.clear();
        shared.result_ready.notify_all();
    }

    /// Number of decoded (including failed) cache entries.
    pub fn cached_len(&self) -> usize {
        lock(&self.inner.shared.state).cache.entries.len()
    }

    /// Total bytes held in the decoded cache.
    pub fn cached_bytes(&self) -> usize {
        lock(&self.inner.shared.state).cache.total_bytes
    }

    /// Configured cache budget in bytes.
    #[cfg(test)]
    pub fn cache_budget_bytes(&self) -> usize {
        lock(&self.inner.shared.state).cache.budget_bytes
    }

    /// Number of bitmaps waiting to decode or currently decoding.
    #[cfg(test)]
    pub fn pending_len(&self) -> usize {
        lock(&self.inner.shared.state).pending.len()
    }

    /// Completion counter, bumped whenever a background decode finishes.
    #[cfg(test)]
    pub fn generation(&self) -> u64 {
        lock(&self.inner.shared.state).generation
    }
}

impl BitmapSource for AppBitmapSource {
    fn client_tables(&self) -> Arc<eostudio_core::client_tables::ClientTables> {
        lock(&self.inner.shared.client_tables).0.clone()
    }

    fn size(&self, r: BitmapRef) -> Option<(u32, u32)> {
        self.load(r).map(|image| (image.width, image.height))
    }

    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        self.load(r)
    }

    fn fitted_marker(&self, r: BitmapRef, max_width: u32, max_height: u32) -> Option<BitmapRef> {
        if r.gfx == EDITOR_MARKER_GFX || r.gfx == CHARACTER_CELL_GFX {
            return None;
        }
        let key = (r, max_width, max_height);
        if let Some(marker) = lock(&self.inner.shared.fitted).by_key.get(&key).copied() {
            return Some(marker);
        }
        let image = self.pixels(r)?;
        let fitted = eostudio_render::map::fitted_marker_image(&image, max_width, max_height)?;
        let mut cache = lock(&self.inner.shared.fitted);
        if let Some(marker) = cache.by_key.get(&key).copied() {
            return Some(marker);
        }
        let id = FITTED_MARKER_BASE.checked_add(cache.next)?;
        cache.next = cache.next.saturating_add(1);
        let marker = BitmapRef::new(EDITOR_MARKER_GFX, id);
        cache.by_key.insert(key, marker);
        cache.by_id.insert(id, Arc::new(fitted));
        Some(marker)
    }

    fn compose_cell(&self, width: u32, height: u32, layers: &[ComposeLayer]) -> Option<BitmapRef> {
        let inputs: Vec<Option<Arc<Rgba8>>> =
            layers.iter().map(|layer| self.load(layer.src)).collect();
        lock(&self.inner.shared.composed).resolve(width, height, layers, &inputs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_core::project::MemoryFs;
    use eostudio_egf::bitmap::Rgba8Image;
    use eostudio_egf::png::encode_png;

    fn tiny_png() -> Vec<u8> {
        let image = Rgba8Image::new(
            2,
            2,
            vec![255, 0, 0, 255, 0, 0, 0, 255, 0, 255, 0, 255, 0, 0, 0, 255],
        )
        .expect("2x2 image");
        encode_png(&image).expect("encode PNG")
    }

    #[test]
    fn synthetic_markers_exist_for_each_editor_overlay_kind() {
        let warp = synthetic_bitmap(eostudio_render::EditorOverlayKind::Warp.marker_ref())
            .expect("warp marker bitmap");
        assert_eq!((warp.width, warp.height), (16, 8));
        let sign = synthetic_bitmap(eostudio_render::EditorOverlayKind::Sign.marker_ref())
            .expect("sign marker bitmap");
        assert_eq!((sign.width, sign.height), (32, 16));
        let highlight = synthetic_bitmap(BitmapRef::new(EDITOR_MARKER_GFX, HIGHLIGHT_MARKER))
            .expect("highlight bitmap");
        assert_eq!((highlight.width, highlight.height), (64, 32));
        let spec =
            synthetic_bitmap(eostudio_render::map::spec_marker_ref(9)).expect("spec marker bitmap");
        assert_eq!((spec.width, spec.height), (64, 32));
        assert!(
            spec.pixel(32, 16)
                .is_some_and(|pixel| pixel[..3] != [0, 0, 0])
        );
        let badge = synthetic_bitmap(eostudio_render::map::stack_badge_ref(12))
            .expect("stack badge bitmap");
        assert_eq!((badge.width, badge.height), (22, 14));
        // Synthetic black background is keyed; unknown ids have no bitmap.
        assert!(synthetic_bitmap(BitmapRef::new(EDITOR_MARKER_GFX, 500)).is_none());
    }

    #[test]
    fn decodes_through_the_worker_pool_and_caches_by_budget() {
        let memory = Arc::new(MemoryFs::new());
        let png = tiny_png();
        memory
            .write("proj/gfx/gfx023/101.png", &png)
            .expect("write PNG");
        let fs: Arc<dyn Fs> = memory;
        let source = AppBitmapSource::with_config(fs.clone(), "proj", 32, 2);
        let r = BitmapRef::new(23, 101);
        let image = source.pixels(r).expect("decoded image");
        assert_eq!((image.width, image.height), (2, 2));
        assert_eq!(source.size(r), Some((2, 2)));
        assert_eq!(source.cached_len(), 1);
        assert_eq!(source.cached_bytes(), image.pixels.len());
        assert_eq!(source.cache_budget_bytes(), 32);
        assert_eq!(source.pending_len(), 0);
        let generation = source.generation();
        assert!(source.pixels(BitmapRef::new(23, 999)).is_none());
        // Failed lookups are cached too, so a missing resource is requested once.
        assert_eq!(source.size(BitmapRef::new(23, 999)), None);
        assert_eq!(source.cached_len(), 2);
        assert_eq!(source.generation(), generation + 1);
        source.prefetch([BitmapRef::new(23, 101), BitmapRef::new(23, 102)]);
        // 101 is already cached so prefetch only schedules 102. A worker may
        // finish it before this line, so wait for the pending set to drain and
        // then assert the failed decode was cached too.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while source.pending_len() != 0 {
            assert!(
                std::time::Instant::now() < deadline,
                "prefetched bitmap did not finish decoding"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(source.cached_len(), 3);
    }

    #[test]
    fn lru_cache_evicts_the_least_recently_used_image() {
        let mut cache = Cache::new(8);
        let a = BitmapRef::new(1, 1);
        let b = BitmapRef::new(1, 2);
        let c = BitmapRef::new(1, 3);
        let image = Arc::new(Rgba8::filled(2, 1, [1, 2, 3, 255]));
        cache.insert(a, Some(image.clone()));
        cache.insert(b, Some(image.clone()));
        assert_eq!(cache.total_bytes, 8);
        // Budget 8 kept only the newest single entry.
        assert!(cache.get(&a).is_none());
        assert!(cache.get(&b).is_some());
        cache.insert(c, Some(image));
        assert!(cache.get(&b).is_none());
        assert!(cache.get(&c).is_some());
    }
    #[test]
    fn r7_warp_rest_art_has_two_calm_colours_landing_outline_and_question_mark() {
        use eostudio_render::map::{
            WARP_INVALID_MARKER, WARP_LANDING_OUTLINE_MARKER, WARP_LOCAL_COLOR, WARP_LOCAL_MARKER,
            WARP_OTHER_COLOR, WARP_OTHER_MARKER,
        };
        let outline = [24u8, 24, 34];
        for (id, size, fill) in [
            (WARP_LOCAL_MARKER, (16, 8), WARP_LOCAL_COLOR),
            (WARP_OTHER_MARKER, (22, 10), WARP_OTHER_COLOR),
        ] {
            let image = synthetic_bitmap(BitmapRef::new(EDITOR_MARKER_GFX, id))
                .expect("warp marker bitmap");
            assert_eq!((image.width, image.height), size);
            let mut fill_pixels = 0usize;
            let mut edge_pixels = 0usize;
            for pixel in image.pixels.as_chunks::<4>().0 {
                if pixel[..3] == [0, 0, 0] {
                    continue;
                }
                if pixel[..3] == fill {
                    fill_pixels += 1;
                } else if pixel[..3] == outline {
                    edge_pixels += 1;
                }
            }
            assert!(fill_pixels > 10, "warp marker {id} has its fill color");
            assert!(
                edge_pixels > 10,
                "warp marker {id} has a one-pixel dark edge"
            );
        }
        let invalid = synthetic_bitmap(BitmapRef::new(EDITOR_MARKER_GFX, WARP_INVALID_MARKER))
            .expect("invalid marker");
        assert_eq!((invalid.width, invalid.height), (32, 16));
        assert!(
            invalid
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[..3] == [255, 255, 255]),
            "the gray marker shows a question mark"
        );
        let landing = synthetic_bitmap(BitmapRef::new(
            EDITOR_MARKER_GFX,
            WARP_LANDING_OUTLINE_MARKER,
        ))
        .expect("landing outline");
        assert_eq!((landing.width, landing.height), (64, 32));
        let dark = landing
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[..3] == outline)
            .count();
        let pale = landing
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[..3] == WARP_LOCAL_COLOR)
            .count();
        assert!(
            dark > 20 && pale > 20,
            "thin dark edge with a pale line inside"
        );
    }
}
