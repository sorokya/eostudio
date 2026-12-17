//! Tile-spec glyphs drawn for the Specs palette and map overlay.
//!
//! The meaning of each value comes from the map schema: `label` is the display
//! name, `color` tints the tile, `glyph` names the drawn shape. The enum
//! values themselves are the stored EMF `MapTileSpec` numbers
//! (`eo-protocol/xml/map/protocol.xml`, `MapTileSpec`). Nothing here hard-codes
//! vanilla spec numbers or variant names.

use eostudio_core::map_model::{spec_attr_str, spec_variant};
use eostudio_core::schema::Schema;

use crate::types::Rgba8;

/// Tile-glyph width in view pixels (one isometric tile footprint).
pub const SPEC_GLYPH_WIDTH: u32 = 64;
/// Tile-glyph height in view pixels.
pub const SPEC_GLYPH_HEIGHT: u32 = 32;

/// Parsed visual style of one tile-spec enum value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpecStyle {
    pub color: [u8; 3],
    pub glyph: SpecGlyph,
}

/// The drawn shape named by a spec enum value's `glyph` attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecGlyph {
    Wall,
    Chair(ChairFacing),
    Chest,
    BankVault,
    NpcBoundary,
    Edge,
    FakeWall,
    Board(u8),
    Jukebox,
    Jump,
    Water,
    Arena,
    AmbientSource,
    TimedSpikes,
    Spikes,
    HiddenSpikes,
    Reserved,
    Text(char),
}

/// Chair facing shown by the seat and arrow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChairFacing {
    Down,
    Left,
    Right,
    Up,
    DownRight,
    UpLeft,
    All,
}

fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

fn parse_glyph(text: &str) -> SpecGlyph {
    let lower = text.to_ascii_lowercase();
    match lower.as_str() {
        "wall" => SpecGlyph::Wall,
        "chair_down" => SpecGlyph::Chair(ChairFacing::Down),
        "chair_left" => SpecGlyph::Chair(ChairFacing::Left),
        "chair_right" => SpecGlyph::Chair(ChairFacing::Right),
        "chair_up" => SpecGlyph::Chair(ChairFacing::Up),
        "chair_down_right" => SpecGlyph::Chair(ChairFacing::DownRight),
        "chair_up_left" => SpecGlyph::Chair(ChairFacing::UpLeft),
        "chair_all" => SpecGlyph::Chair(ChairFacing::All),
        "chest" => SpecGlyph::Chest,
        "bank_vault" => SpecGlyph::BankVault,
        "npc_boundary" => SpecGlyph::NpcBoundary,
        "edge" => SpecGlyph::Edge,
        "fake_wall" => SpecGlyph::FakeWall,
        "jukebox" => SpecGlyph::Jukebox,
        "jump" => SpecGlyph::Jump,
        "water" => SpecGlyph::Water,
        "arena" => SpecGlyph::Arena,
        "ambient_source" => SpecGlyph::AmbientSource,
        "timed_spikes" => SpecGlyph::TimedSpikes,
        "spikes" => SpecGlyph::Spikes,
        "hidden_spikes" => SpecGlyph::HiddenSpikes,
        "reserved" => SpecGlyph::Reserved,
        other => {
            if let Some(digit) = other.strip_prefix("board")
                && let Ok(number) = digit.parse::<u8>()
                && (1..=8).contains(&number)
            {
                return SpecGlyph::Board(number);
            }
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(ch), None) => SpecGlyph::Text(ch),
                _ => SpecGlyph::Reserved,
            }
        }
    }
}

/// Colour and glyph shape for a stored tile spec value, read from the spec
/// enum's `color` and `glyph` attributes in the map schema.
pub fn spec_style(schema: &Schema, value: i32) -> SpecStyle {
    let color = spec_attr_str(schema, value, "color")
        .and_then(parse_hex_color)
        .unwrap_or([140, 140, 140]);
    let glyph = spec_attr_str(schema, value, "glyph")
        .map(parse_glyph)
        .unwrap_or(SpecGlyph::Reserved);
    SpecStyle { color, glyph }
}

/// Display name of a tile spec, from its enum value's `label` attribute or
/// variant name.
pub fn spec_name(schema: &Schema, value: i32) -> String {
    spec_attr_str(schema, value, "label")
        .map(str::to_owned)
        .or_else(|| spec_variant(schema, value).map(str::to_owned))
        .unwrap_or_else(|| format!("spec {value}"))
}

/// Draws the 64x32 isometric tile glyph for a stored spec value. Pixels outside
/// the tile diamond stay pure black (the client colour key / transparent in
/// the palette).
pub fn spec_bitmap(schema: &Schema, value: i32) -> Rgba8 {
    let style = spec_style(schema, value);
    draw_spec(style.color, style.glyph)
}

fn scale(color: [u8; 3], num: u32, den: u32) -> [u8; 3] {
    [
        u8::try_from(u32::from(color[0]) * num / den).unwrap_or(255),
        u8::try_from(u32::from(color[1]) * num / den).unwrap_or(255),
        u8::try_from(u32::from(color[2]) * num / den).unwrap_or(255),
    ]
}

fn darken(color: [u8; 3], amount: u8) -> [u8; 3] {
    [
        color[0].saturating_sub(amount).max(8),
        color[1].saturating_sub(amount).max(8),
        color[2].saturating_sub(amount).max(8),
    ]
}

fn lighten(color: [u8; 3], amount: u8) -> [u8; 3] {
    [
        color[0].saturating_add(amount),
        color[1].saturating_add(amount),
        color[2].saturating_add(amount),
    ]
}

fn mix(a: [u8; 3], b: [u8; 3], num: u32, den: u32) -> [u8; 3] {
    let blend = |x: u8, y: u8| -> u8 {
        let x = u32::from(x) * (den - num) + u32::from(y) * num;
        u8::try_from(x / den).unwrap_or(255)
    };
    [blend(a[0], b[0]), blend(a[1], b[1]), blend(a[2], b[2])]
}

fn put(image: &mut Rgba8, x: i32, y: i32, color: [u8; 3]) {
    if x < 0 || y < 0 || x >= image.width as i32 || y >= image.height as i32 {
        return;
    }
    image.set_pixel(x as u32, y as u32, [color[0], color[1], color[2], 255]);
}

fn fill_rect(image: &mut Rgba8, x0: i32, y0: i32, x1: i32, y1: i32, color: [u8; 3]) {
    for y in y0..=y1 {
        for x in x0..=x1 {
            put(image, x, y, color);
        }
    }
}

fn rect_outline(image: &mut Rgba8, x0: i32, y0: i32, x1: i32, y1: i32, color: [u8; 3]) {
    for x in x0..=x1 {
        put(image, x, y0, color);
        put(image, x, y1, color);
    }
    for y in y0..=y1 {
        put(image, x0, y, color);
        put(image, x1, y, color);
    }
}

fn line(image: &mut Rgba8, x0: i32, y0: i32, x1: i32, y1: i32, color: [u8; 3]) {
    let mut x = x0;
    let mut y = y0;
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    for _ in 0..1024 {
        put(image, x, y, color);
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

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
        _ => [
            "00000", "00000", "00000", "00000", "00000", "00000", "00000",
        ],
    }
}

fn draw_glyph(
    image: &mut Rgba8,
    ch: char,
    center_x: i32,
    center_y: i32,
    color: [u8; 3],
    shadow: bool,
    scale: i32,
) {
    let rows = glyph_rows(ch);
    let scale = scale.max(1);
    let left = center_x - (5 * scale) / 2;
    let top = center_y - (7 * scale) / 2;
    for (row_index, row) in rows.iter().enumerate() {
        for (col_index, bit) in row.bytes().enumerate() {
            if bit != b'1' {
                continue;
            }
            let x = left + col_index as i32 * scale;
            let y = top + row_index as i32 * scale;
            if shadow {
                for dy in 0..scale {
                    for dx in 0..scale {
                        put(image, x + dx + 1, y + dy + 1, [20, 20, 24]);
                    }
                }
            }
            for dy in 0..scale {
                for dx in 0..scale {
                    put(image, x + dx, y + dy, color);
                }
            }
        }
    }
}

fn arrow_len(image: &mut Rgba8, x: i32, y: i32, dx: i32, dy: i32, len: i32, color: [u8; 3]) {
    let tip = (x + dx * len, y + dy * len);
    let head = (len / 3).clamp(3, 5);
    for offset in [-1, 0, 1] {
        let ox = if dy != 0 { offset } else { 0 };
        let oy = if dx != 0 { offset } else { 0 };
        line(
            image,
            x + ox,
            y + oy,
            tip.0 + ox - dx,
            tip.1 + oy - dy,
            color,
        );
    }
    if dx == 0 {
        for sign in [-1, 1] {
            for offset in [0, 1] {
                line(
                    image,
                    tip.0 + sign * head,
                    tip.1 - dy * head + offset,
                    tip.0,
                    tip.1 + offset,
                    color,
                );
            }
        }
    } else if dy == 0 {
        for sign in [-1, 1] {
            for offset in [0, 1] {
                line(
                    image,
                    tip.0 - dx * head + offset,
                    tip.1 + sign * head,
                    tip.0 + offset,
                    tip.1,
                    color,
                );
            }
        }
    } else {
        for offset in [0, 1] {
            line(
                image,
                tip.0 - dx * head,
                tip.1 + offset,
                tip.0,
                tip.1 + offset,
                color,
            );
            line(
                image,
                tip.0 + offset,
                tip.1 - dy * head,
                tip.0 + offset,
                tip.1,
                color,
            );
        }
    }
}

fn arrow(image: &mut Rgba8, x: i32, y: i32, dx: i32, dy: i32, color: [u8; 3]) {
    arrow_len(image, x, y, dx, dy, 5, color);
}

fn chair_arrow(image: &mut Rgba8, x: i32, y: i32, dx: i32, dy: i32, color: [u8; 3]) {
    arrow_len(image, x + 1, y + 1, dx, dy, 13, [22, 22, 28]);
    arrow_len(image, x, y, dx, dy, 13, color);
}

fn draw_spec(base: [u8; 3], glyph: SpecGlyph) -> Rgba8 {
    let mut image = Rgba8::filled(SPEC_GLYPH_WIDTH, SPEC_GLYPH_HEIGHT, [0, 0, 0, 255]);
    let border = lighten(base, 42);
    let rim = darken(base, 36);
    let fill = scale(base, 72, 100);
    for y in 0..SPEC_GLYPH_HEIGHT as i32 {
        for x in 0..SPEC_GLYPH_WIDTH as i32 {
            let dx = ((2 * x + 1) - SPEC_GLYPH_WIDTH as i32).abs();
            let dy = ((2 * y + 1) - SPEC_GLYPH_HEIGHT as i32).abs();
            let metric = dx + 2 * dy;
            if metric > 64 {
                continue;
            }
            let color = if metric >= 58 {
                border
            } else if metric >= 52 {
                rim
            } else {
                fill
            };
            put(&mut image, x, y, color);
        }
    }
    let bright = mix(base, [255, 255, 255], 180, 255);
    let dark = scale(base, 38, 100);
    let outline = [22, 22, 28];
    match glyph {
        SpecGlyph::Wall => {
            // A solid stone block: light top face and two shaded sides.
            let top = lighten(base, 48);
            let left_face = scale(base, 70, 100);
            let right_face = scale(base, 48, 100);
            for y in 5..=15 {
                let half = (y - 3).clamp(0, 12);
                for x in (32 - half)..=(31 + half) {
                    put(&mut image, x, y, top);
                }
            }
            for y in 16..=27 {
                let yt = y - 16;
                let left = 32 - 12 - yt / 2;
                let right = 32 + 12 + yt / 2;
                for x in left..=32 {
                    put(&mut image, x, y, left_face);
                }
                for x in 33..=right {
                    put(&mut image, x, y, right_face);
                }
            }
            line(&mut image, 20, 16, 32, 10, border);
            line(&mut image, 32, 10, 44, 16, border);
            line(&mut image, 32, 10, 32, 27, outline);
            for (i, y) in [20, 24].into_iter().enumerate() {
                let off = i as i32;
                line(&mut image, 24 + off, y, 31, y + 2, outline);
                line(&mut image, 33, y + 2, 40 - off, y, outline);
            }
        }
        SpecGlyph::Chair(facing) => {
            // A wooden chair with a separate bold arrow showing its facing.
            let wood = mix(base, [255, 232, 190], 150, 255);
            let wood_dark = scale(base, 55, 100);
            let (chair_x0, chair_x1) = if facing == ChairFacing::All {
                (17, 43)
            } else {
                (9, 31)
            };
            let mid = (chair_x0 + chair_x1) / 2;
            fill_rect(&mut image, chair_x0, 14, chair_x1, 19, wood);
            rect_outline(&mut image, chair_x0, 14, chair_x1, 19, outline);
            fill_rect(
                &mut image,
                chair_x0 + 2,
                19,
                chair_x1 - 2,
                23,
                mix(wood, [255, 255, 255], 60, 255),
            );
            rect_outline(&mut image, chair_x0 + 2, 19, chair_x1 - 2, 23, outline);
            fill_rect(&mut image, chair_x0 + 1, 7, chair_x1 - 1, 12, wood_dark);
            rect_outline(&mut image, chair_x0 + 1, 7, chair_x1 - 1, 12, outline);
            line(&mut image, mid, 8, mid, 12, wood);
            fill_rect(&mut image, chair_x0 + 3, 24, chair_x0 + 5, 27, wood_dark);
            fill_rect(&mut image, chair_x1 - 5, 24, chair_x1 - 3, 27, wood_dark);
            let marker = [255, 246, 170];
            match facing {
                ChairFacing::Down => chair_arrow(&mut image, 49, 7, 0, 1, marker),
                ChairFacing::Up => chair_arrow(&mut image, 49, 25, 0, -1, marker),
                ChairFacing::Left => chair_arrow(&mut image, 59, 16, -1, 0, marker),
                ChairFacing::Right => chair_arrow(&mut image, 38, 16, 1, 0, marker),
                ChairFacing::DownRight => chair_arrow(&mut image, 38, 7, 1, 1, marker),
                ChairFacing::UpLeft => chair_arrow(&mut image, 58, 25, -1, -1, marker),
                ChairFacing::All => {
                    arrow_len(&mut image, 32, 4, 0, -1, 5, marker);
                    arrow_len(&mut image, 32, 28, 0, 1, 5, marker);
                    arrow_len(&mut image, 9, 16, -1, 0, 5, marker);
                    arrow_len(&mut image, 55, 16, 1, 0, 5, marker);
                }
            }
        }
        SpecGlyph::Chest => {
            let body = lighten(base, 26);
            let lid = lighten(base, 52);
            fill_rect(&mut image, 18, 12, 45, 25, body);
            rect_outline(&mut image, 18, 12, 45, 25, outline);
            fill_rect(&mut image, 18, 12, 45, 16, lid);
            line(&mut image, 18, 17, 45, 17, outline);
            for x in [24, 39] {
                fill_rect(&mut image, x, 12, x + 1, 25, dark);
            }
            fill_rect(&mut image, 30, 16, 33, 20, [255, 236, 150]);
            rect_outline(&mut image, 30, 16, 33, 20, outline);
            put(&mut image, 32, 18, outline);
        }
        SpecGlyph::BankVault => {
            let door = lighten(base, 38);
            fill_rect(&mut image, 19, 6, 44, 25, door);
            rect_outline(&mut image, 19, 6, 44, 25, outline);
            rect_outline(&mut image, 22, 9, 41, 22, dark);
            let dial = [255, 224, 120];
            for y in 9..=21i32 {
                for x in 26..=37i32 {
                    let dx = x - 32;
                    let dy = y - 15;
                    let metric = dx.abs() + dy.abs();
                    if metric <= 5 {
                        let c = if metric == 5 {
                            outline
                        } else if metric >= 3 {
                            dial
                        } else {
                            lighten(base, 70)
                        };
                        put(&mut image, x, y, c);
                    }
                }
            }
            line(&mut image, 32, 12, 32, 18, outline);
            line(&mut image, 29, 15, 35, 15, outline);
            // Coin stack at the bottom right.
            for (i, x) in [36, 39, 42].into_iter().enumerate() {
                fill_rect(
                    &mut image,
                    x,
                    25 - i as i32,
                    x + 3,
                    27 - i as i32,
                    [255, 220, 110],
                );
            }
        }
        SpecGlyph::NpcBoundary => {
            // Red dashed fence around the tile diamond.
            let fence = lighten(base, 55);
            for y in (5..=27i32).step_by(2) {
                for x in 0..64i32 {
                    let dx = ((2 * x + 1) - 64).abs();
                    let dy = ((2 * y + 1) - 32).abs();
                    if (dx + 2 * dy).abs_diff(52) <= 3 && (x / 4 + y / 4) % 2 == 0 {
                        put(&mut image, x, y, fence);
                    }
                }
            }
            for x in [16, 32, 48] {
                for y in 10..=25 {
                    if (y / 3) % 2 == 0 {
                        put(&mut image, x, y, fence);
                    }
                }
            }
        }
        SpecGlyph::Edge => {
            // A black void opening with a jagged rim.
            for y in 4..=28i32 {
                for x in 4..=60i32 {
                    let dx = ((2 * x + 1) - 64).abs();
                    let dy = ((2 * y + 1) - 32).abs();
                    let metric = dx + 2 * dy;
                    if metric < 50 {
                        let jag = (x * 7 + y * 5) % 5;
                        let c = if metric + jag > 47 {
                            [20, 20, 28]
                        } else {
                            [8, 8, 14]
                        };
                        put(&mut image, x, y, c);
                    }
                }
            }
        }
        SpecGlyph::FakeWall => {
            // A translucent-looking block: pale faces with a broken/checkered
            // edge so the tile underneath reads through.
            let pale = mix(base, [240, 244, 236], 150, 255);
            for y in 6..=25 {
                for x in 20..=43 {
                    if (x + y) % 2 == 0 || !(12..=21).contains(&y) {
                        let c = if y < 12 {
                            mix(pale, [255, 255, 255], 90, 255)
                        } else {
                            pale
                        };
                        put(&mut image, x, y, c);
                    }
                }
            }
            line(&mut image, 20, 12, 32, 6, outline);
            line(&mut image, 32, 6, 43, 12, outline);
            line(&mut image, 20, 12, 20, 25, outline);
            line(&mut image, 43, 12, 43, 25, outline);
            line(&mut image, 32, 6, 32, 25, dark);
            for y in (14..=24).step_by(4) {
                line(&mut image, 22, y, 30, y + 3, border);
                line(&mut image, 34, y + 3, 42, y, border);
            }
        }
        SpecGlyph::Board(number) => {
            let board = mix(base, [242, 220, 164], 120, 255);
            fill_rect(&mut image, 15, 5, 49, 20, board);
            rect_outline(&mut image, 15, 5, 49, 20, outline);
            rect_outline(&mut image, 17, 7, 47, 18, dark);
            fill_rect(&mut image, 30, 20, 33, 27, dark);
            rect_outline(&mut image, 30, 20, 33, 27, outline);
            draw_glyph(
                &mut image,
                char::from_digit(u32::from(number), 10).unwrap_or('?'),
                32,
                14,
                outline,
                false,
                2,
            );
        }
        SpecGlyph::Jukebox => {
            // A musical note.
            let note = mix(base, [255, 240, 250], 140, 255);
            for y in 7..=21 {
                put(&mut image, 37, y, note);
                put(&mut image, 38, y, note);
            }
            for y in 7..=10 {
                for x in 27..=38 {
                    put(&mut image, x, y, note);
                }
            }
            for y in 19..=23 {
                for x in 23..=32 {
                    let dx = x - 28;
                    let dy = y - 21;
                    if dx * dx / 9 + dy * dy / 4 <= 2 {
                        put(&mut image, x, y, note);
                    }
                }
            }
        }
        SpecGlyph::Jump => {
            // A curved jump arc with an arrowhead.
            let arc = bright;
            for x in 16..=47 {
                let t = (x - 16) as f64 / 31.0;
                let y = 24.0 - (1.0 - (2.0 * t - 1.0).powi(2)) * 14.0;
                put(&mut image, x, y.round() as i32, arc);
                put(&mut image, x, y.round() as i32 + 1, arc);
            }
            arrow(&mut image, 42, 15, 1, -1, arc);
        }
        SpecGlyph::Water => {
            let wave = mix(base, [190, 228, 255], 150, 255);
            for row in [11, 16, 21] {
                for x in 14..=49 {
                    let y = row + (((x - 14) as f64 / 6.0).sin() * 2.0).round() as i32;
                    put(&mut image, x, y, wave);
                    if row == 16 {
                        put(&mut image, x, y + 1, lighten(base, 30));
                    }
                }
            }
        }
        SpecGlyph::Arena => {
            // Crossed swords.
            let blade = [236, 240, 246];
            let hilt = [214, 164, 72];
            line(&mut image, 17, 8, 44, 24, outline);
            line(&mut image, 18, 8, 45, 24, blade);
            line(&mut image, 47, 8, 20, 24, outline);
            line(&mut image, 46, 8, 19, 24, blade);
            line(&mut image, 18, 22, 22, 26, hilt);
            line(&mut image, 46, 22, 42, 26, hilt);
            line(&mut image, 22, 26, 26, 22, hilt);
            line(&mut image, 42, 26, 38, 22, hilt);
        }
        SpecGlyph::AmbientSource => {
            // A speaker with sound waves.
            let cone = mix(base, [240, 250, 220], 130, 255);
            fill_rect(&mut image, 17, 13, 23, 19, cone);
            rect_outline(&mut image, 17, 13, 23, 19, outline);
            for i in 0..10 {
                let y = 16 - i;
                let x = 24 + i;
                fill_rect(&mut image, x, y, 26 + i, 16 + i, cone);
            }
            line(&mut image, 24, 11, 34, 6, outline);
            line(&mut image, 24, 21, 34, 26, outline);
            line(&mut image, 34, 6, 34, 26, outline);
            for r in [4i32, 8] {
                for x in 36..=46 {
                    let dx = x - 36;
                    let dy = (((r * r - dx * dx).max(0)) as f64).sqrt().round() as i32;
                    put(&mut image, x, 16 - dy, bright);
                    put(&mut image, x, 16 + dy, bright);
                }
            }
        }
        SpecGlyph::TimedSpikes | SpecGlyph::Spikes | SpecGlyph::HiddenSpikes => {
            let hidden = glyph == SpecGlyph::HiddenSpikes;
            let spike = if hidden {
                mix(base, [190, 180, 180], 120, 255)
            } else {
                mix(base, [255, 230, 210], 90, 255)
            };
            let spike_dark = if hidden {
                darken(base, 40)
            } else {
                darken(base, 70)
            };
            for (cx, tip_y, base_y) in [(22i32, 9i32, 24i32), (32, 6, 24), (42, 9, 24)] {
                for y in tip_y..=base_y {
                    let half = (y - tip_y) / 4;
                    for x in (cx - half)..=(cx + half) {
                        put(&mut image, x, y, if x == cx { spike } else { spike_dark });
                    }
                }
                if hidden && (cx + tip_y) % 2 == 0 {
                    for y in (tip_y + 2..=base_y).step_by(4) {
                        put(&mut image, cx, y, outline);
                    }
                }
            }
            if glyph == SpecGlyph::TimedSpikes {
                // Small clock at the upper left: rim, hands.
                let clock = [255, 236, 150];
                for y in 4..=16i32 {
                    for x in 7..=19i32 {
                        let dx = x - 13;
                        let dy = y - 10;
                        if dx * dx + dy * dy <= 34 {
                            let rim = dx * dx + dy * dy >= 24;
                            put(&mut image, x, y, if rim { outline } else { clock });
                        }
                    }
                }
                line(&mut image, 13, 10, 13, 6, outline);
                line(&mut image, 13, 10, 17, 11, outline);
            }
        }
        SpecGlyph::Reserved => {
            draw_glyph(&mut image, '?', 32, 16, [240, 240, 240], true, 2);
        }
        SpecGlyph::Text(ch) => {
            draw_glyph(&mut image, ch, 32, 16, [255, 255, 255], true, 2);
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_core::schema::presets;

    #[test]
    fn preset_tile_spec_values_match_eo_protocol() {
        let expected = [
            ("wall", 0),
            ("chair_down", 1),
            ("chair_left", 2),
            ("chair_right", 3),
            ("chair_up", 4),
            ("chair_down_right", 5),
            ("chair_up_left", 6),
            ("chair_all", 7),
            ("reserved8", 8),
            ("chest", 9),
            ("reserved10", 10),
            ("reserved11", 11),
            ("reserved12", 12),
            ("reserved13", 13),
            ("reserved14", 14),
            ("reserved15", 15),
            ("bank_vault", 16),
            ("npc_boundary", 17),
            ("edge", 18),
            ("fake_wall", 19),
            ("board1", 20),
            ("board2", 21),
            ("board3", 22),
            ("board4", 23),
            ("board5", 24),
            ("board6", 25),
            ("board7", 26),
            ("board8", 27),
            ("jukebox", 28),
            ("jump", 29),
            ("water", 30),
            ("reserved31", 31),
            ("arena", 32),
            ("ambient_source", 33),
            ("timed_spikes", 34),
            ("spikes", 35),
            ("hidden_spikes", 36),
        ];
        for preset in presets::preset_names() {
            let schema = presets::load_table(preset, "maps").expect("maps schema");
            let definition = schema.enum_def("TileSpec").expect("TileSpec enum");
            assert_eq!(definition.values.len(), expected.len(), "{preset}");
            for (name, value) in expected {
                assert_eq!(
                    definition.value(name),
                    Some(value),
                    "{preset}: {name} is stored as {value}"
                );
            }
            assert_eq!(
                schema.enum_attr_str("TileSpec", "reserved8", "label"),
                Some("Reserved 8"),
                "{preset}: reserved8 keeps its protocol name"
            );
            assert_eq!(
                schema.enum_attr_str("TileSpec", "chest", "label"),
                Some("Chest"),
                "{preset}: chest label drives the validation warning"
            );
            assert_eq!(
                schema.enum_attr_str("TileSpec", "timed_spikes", "trap"),
                None,
                "trap is an int attribute"
            );
            assert_eq!(
                schema.enum_attr_int("TileSpec", "timed_spikes", "trap"),
                Some(1),
                "{preset}: timed spikes hide the object layer before reveal"
            );
            assert_eq!(
                schema.enum_attr_int("TileSpec", "hidden_spikes", "hidden"),
                Some(1),
                "{preset}: hidden spikes hide the object layer unless a player is on them"
            );
        }
    }

    #[test]
    fn every_preset_spec_draws_a_distinct_nonempty_glyph() {
        for preset in presets::preset_names() {
            let schema = presets::load_table(preset, "maps").expect("maps schema");
            let (_, definition) =
                eostudio_core::map_model::spec_enum_def(&schema).expect("spec enum");
            let mut seen = std::collections::HashSet::new();
            for value in definition.values.values() {
                let value = i32::try_from(*value).expect("spec value");
                let image = spec_bitmap(&schema, value);
                assert_eq!(
                    (image.width, image.height),
                    (SPEC_GLYPH_WIDTH, SPEC_GLYPH_HEIGHT)
                );
                let visible = image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|pixel| pixel[..3] != [0, 0, 0])
                    .count();
                assert!(visible > 100, "{preset} spec {value} draws a glyph");
            }
            for value in 0..=36 {
                let image = spec_bitmap(&schema, value);
                seen.insert(image.pixels);
            }
            // Distinct glyph shapes (the six reserved values intentionally share
            // the same grey "?", so there are fewer than 37 unique images).
            assert!(seen.len() >= 20, "{preset}: {} unique glyphs", seen.len());
            assert_eq!(spec_name(&schema, 9), "Chest", "{preset}: spec 9 is Chest");
        }
    }
}
