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

const WALL_ART: [&str; 12] = [
    "................",
    "..############..",
    "..#llllglllll#..",
    "..#llllglllll#..",
    "..#gggggggggg#..",
    "..#llgllllgll#..",
    "..#llgllllgll#..",
    "..#gggggggggg#..",
    "..#llllglllll#..",
    "..############..",
    "................",
    "................",
];

const CHEST_ART: [&str; 12] = [
    "................",
    "..############..",
    "..#TTTTTTTTTT#..",
    "..#TTTTTTTTTT#..",
    "..#TTTTTTTTTT#..",
    "..############..",
    "..#TTTTYYTTTT#..",
    "..#TTTYYYYTTT#..",
    "..#TTTYYYYTTT#..",
    "..############..",
    "................",
    "................",
];

const VAULT_ART: [&str; 12] = [
    "................",
    "...##########...",
    "..#gggggggggg#..",
    "..#gllllllllg#..",
    "..#glll##lllg#..",
    "..#gll#gg#llg#..",
    "..#gll#gg#llg#..",
    "..#glll##lllg#..",
    "..#gllllllllg#..",
    "..#gggggggggg#..",
    "...##########...",
    "................",
];

const BARRIER_ART: [&str; 12] = [
    "................",
    "...####....##...",
    "..#FFFF#...#B#..",
    "..#FFFF#...#B#..",
    "...####....#B#..",
    "..######...#B#..",
    ".#BBBBBB#..#B#..",
    ".#BBBBBB#..#B#..",
    ".#BB#BB#...#B#..",
    ".#BB#BB#...#B#..",
    ".#BB#BB#...#B#..",
    ".####.##...###..",
];

const FAKE_WALL_ART: [&str; 12] = [
    "................",
    "..############..",
    "..#ggglllgggl#..",
    "..#ggglllgggl#..",
    "..#gggg##gggg#..",
    "..#glll##glll#..",
    "..#glll##glll#..",
    "..#gggg##gggg#..",
    "..#glllggglll#..",
    "..#glllggglll#..",
    "..############..",
    "................",
];

const JUKEBOX_ART: [&str; 12] = [
    "................",
    ".....#######....",
    ".....#VVVVV#....",
    ".....#VVVVV#....",
    ".....#V...V#....",
    ".....#V...V#....",
    ".....#V...####..",
    ".....#V..#PPPP#.",
    "...####..#PPPP#.",
    "..#PPP#..#PPPP#.",
    "..#PPP#..######.",
    "..#####.........",
];

const AMBIENT_ART: [&str; 12] = [
    "......###.......",
    ".....##W#.......",
    "....##WW#...Y...",
    "#####WWW#..Y.Y..",
    "#WWWWWWW#.Y.YY..",
    "#WWWWWWW#..YYY..",
    "#WWWWWWW#..YYY..",
    "#WWWWWWW#.Y.YY..",
    "#####WWW#..Y.Y..",
    "....##WW#...Y...",
    ".....##W#.......",
    "......###.......",
];

const RESERVED_ART: [&str; 12] = [
    "................",
    "................",
    "................",
    "....########....",
    "....#gggggg#....",
    "....#gggggg#....",
    "....#gggggg#....",
    "....#gggggg#....",
    "....#gggggg#....",
    "....#gggggg#....",
    "....########....",
    "................",
];

const BOARD_ART: [&str; 12] = [
    "................",
    "..############..",
    "..#NTTTTTTTTN#..",
    "..#NTTTTTTTTN#..",
    "..#NTTTTTTTTN#..",
    "..#NTTTTTTTTN#..",
    "..#NTTTTTTTTN#..",
    "..#NTTTTTTTTN#..",
    "..#NTTTTTTTTN#..",
    "..#NNNNNNNNNN#..",
    "..############..",
    "................",
];

const CHAIR_DOWN_ART: [&str; 12] = [
    "................",
    ".....######.....",
    ".....#AAAA#.....",
    ".....#ATTA#.....",
    ".....#ATTA#.....",
    ".....#AAAA#.....",
    ".....######.....",
    "....##TTTT##....",
    "....#AAAAAA#....",
    "....#TTTTTT#....",
    "....##T##T##....",
    "................",
];

const CHAIR_LEFT_ART: [&str; 12] = [
    "................",
    "..........####..",
    "..........#AA#..",
    "..........#TA#..",
    "..........#TA#..",
    "..........#AA#..",
    "...###########..",
    "...#AAAAAAAAA#..",
    "...#TTTTTTTTT#..",
    "...###########..",
    "...#T#.....#T#..",
    "...###.....###..",
];

const CHAIR_RIGHT_ART: [&str; 12] = [
    "................",
    "..####..........",
    "..#AA#..........",
    "..#AT#..........",
    "..#AT#..........",
    "..#AA#..........",
    "..###########...",
    "..#AAAAAAAAA#...",
    "..#TTTTTTTTT#...",
    "..###########...",
    "..#T#.....#T#...",
    "..###.....###...",
];

const CHAIR_UP_ART: [&str; 12] = [
    "................",
    "....##T##T##....",
    "....#TTTTTT#....",
    "....#AAAAAA#....",
    "....##TTTT##....",
    ".....######.....",
    ".....#AAAA#.....",
    ".....#ATTA#.....",
    ".....#ATTA#.....",
    ".....#AAAA#.....",
    ".....######.....",
    "................",
];

const CHAIR_DOWN_RIGHT_ART: [&str; 12] = [
    "................",
    "....####........",
    "...#AAAA#.......",
    "..#AAAAAA#......",
    "..#AA##AA#......",
    "..###TTTT###....",
    "....#TTTTTT#....",
    "....#ATTTTA#....",
    "....#TTTTTT#....",
    "....##T##T##....",
    ".....#....#.....",
    "................",
];

const CHAIR_UP_LEFT_ART: [&str; 12] = [
    "................",
    ".....#....#.....",
    "....##T##T##....",
    "....#TTTTTT#....",
    "....#ATTTTA#....",
    "....#TTTTTT#....",
    "....###TTTT###..",
    "......#AA##AA#..",
    "......#AAAAAA#..",
    ".......#AAAA#...",
    "........####....",
    "................",
];

const CHAIR_ALL_ART: [&str; 12] = [
    "................",
    "..############..",
    "..#AAAAAAAAAA#..",
    "..#A##TTTT##A#..",
    "..#A#TTTTTT#A#..",
    "..#A#TTTTTT#A#..",
    "..#A#TTTTTT#A#..",
    "..#A#TTTTTT#A#..",
    "..#A##TTTT##A#..",
    "..#AAAAAAAAAA#..",
    "..############..",
    "................",
];

const SPIKES_ART: [&str; 12] = [
    "................",
    "................",
    "................",
    "..###..###.###..",
    ".##l####l###l##.",
    "##lll##lll#lll##",
    "#llllllllllllll#",
    "llllllllllllllll",
    "llllllllllllllll",
    "#gggggggggggggg#",
    "#gggggggggggggg#",
    "################",
];

const TIMED_SPIKES_ART: [&str; 12] = [
    "................",
    "...###..........",
    "..##Y##.........",
    ".##Y#Y##........",
    ".#YY##Y#........",
    ".##YYY##........",
    "..##Y#####.###..",
    ".#######l###l##.",
    "##lll##lll#lll##",
    "#llllllllllllll#",
    "#llllllllllllll#",
    "################",
];

const HIDDEN_SPIKES_ART: [&str; 12] = [
    "................",
    "................",
    "................",
    "...#...#.#.#.#..",
    "..#g#.#.g.#.g.#.",
    ".#ggg#.ggg.ggg.#",
    "#gggggggggggggg.",
    "gggggggggggggggg",
    "gggggggggggggggg",
    ".gggggggggggggg#",
    "#gggggggggggggg.",
    ".#.#.#.#.#.#.#.#",
];

const WATER_ART: [&str; 12] = [
    "................",
    "..##..##..##....",
    ".#CC##CC##CC#...",
    "#CCCCCCCCCCCC#..",
    "#BBBBBBBBBBBB#..",
    ".############...",
    "..##..##..##....",
    ".#CC##CC##CC#...",
    "#CCCCCCCCCCCC#..",
    "#BBBBBBBBBBBB#..",
    ".############...",
    "................",
];

const JUMP_ART: [&str; 12] = [
    "................",
    "................",
    "................",
    ".....########...",
    "....##BBBBBB###.",
    "...##BBBBBBB#B#.",
    "..##BBB###BBBB#.",
    ".##BBB##.##BBB#.",
    ".#BBBB#..#BBBB#.",
    ".#BBB##..####B#.",
    ".#BB##......###.",
    ".####...........",
];

const ARENA_ART: [&str; 12] = [
    "................",
    "..#l#......#l#..",
    "..#ll#....#ll#..",
    "...#ll#..#ll#...",
    "....#ll##ll#....",
    ".....#llll#.....",
    "....##llll##....",
    "...#ll####ll#...",
    "..#YY#....#YY#..",
    ".#YY#......#YY#.",
    ".#Y#........#Y#.",
    "..##........##..",
];

const EDGE_ART: [&str; 12] = [
    "................",
    "................",
    "................",
    "................",
    ".####.####.####.",
    ".#WW#.#WW#.#WW#.",
    ".#WW#.#WW#.#WW#.",
    ".####.####.####.",
    "................",
    "................",
    "................",
    "................",
];

fn mix(a: [u8; 3], b: [u8; 3], num: u32, den: u32) -> [u8; 3] {
    let blend = |x: u8, y: u8| -> u8 {
        let x = u32::from(x) * (den - num) + u32::from(y) * num;
        u8::try_from(x / den).unwrap_or(255)
    };
    [blend(a[0], b[0]), blend(a[1], b[1]), blend(a[2], b[2])]
}

fn put_rgba(image: &mut Rgba8, x: i32, y: i32, color: [u8; 3], alpha: u8) {
    if x < 0 || y < 0 || x >= image.width as i32 || y >= image.height as i32 {
        return;
    }
    image.set_pixel(x as u32, y as u32, [color[0], color[1], color[2], alpha]);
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

/// The fixed palette shared by the 16x16 application icon set
/// (`crates/eostudio/src/icons.rs:15-47`). The spec pixel art uses the same
/// dark navy outlines, top-left highlights and accent colours.
fn icon_rgb(ch: u8) -> Option<[u8; 3]> {
    Some(match ch {
        b'#' => [30, 30, 42],
        b'k' => [56, 56, 68],
        b'W' => [255, 255, 255],
        b'w' => [248, 248, 232],
        b'l' => [216, 216, 208],
        b'g' => [158, 158, 158],
        b'd' => [104, 104, 112],
        b'B' => [42, 92, 168],
        b'b' => [22, 58, 112],
        b'c' => [120, 176, 232],
        b'C' => [200, 224, 248],
        b'R' => [200, 48, 48],
        b'r' => [122, 24, 24],
        b'p' => [240, 144, 128],
        b'G' => [58, 154, 80],
        b'e' => [26, 90, 42],
        b'E' => [144, 216, 144],
        b'Y' => [240, 200, 56],
        b'y' => [168, 120, 24],
        b'L' => [255, 244, 168],
        b'O' => [224, 128, 40],
        b'o' => [248, 176, 96],
        b'N' => [122, 74, 32],
        b'n' => [74, 42, 16],
        b'T' => [216, 176, 120],
        b'A' => [240, 216, 168],
        b'F' => [232, 184, 144],
        b'f' => [184, 128, 80],
        b'P' => [112, 64, 160],
        b'V' => [192, 160, 232],
        _ => return None,
    })
}

/// A 16x12 pixel-art icon drawn at 2x (32x24) in the centre of the 64x32
/// isometric tile. The palette thumbnail scales it to 16x12 crisp pixels; on
/// the map the 2x2 chunks stay legible at every zoom step.
fn paint_icon_rows(image: &mut Rgba8, rows: &[&str; 12]) {
    for (row, text) in rows.iter().enumerate() {
        for (col, ch) in text.bytes().enumerate() {
            let Some(color) = icon_rgb(ch) else {
                continue;
            };
            let x = 16 + col as i32 * 2;
            let y = 4 + row as i32 * 2;
            for dy in 0..2 {
                for dx in 0..2 {
                    put_rgba(image, x + dx, y + dy, color, 255);
                }
            }
        }
    }
}

fn paint_glyph(image: &mut Rgba8, ch: char, origin_col: i32, origin_row: i32, color: [u8; 3]) {
    let rows = glyph_rows(ch);
    let mut any = false;
    for (dy, row) in rows.iter().enumerate() {
        for (dx, bit) in row.bytes().enumerate() {
            if bit != b'1' {
                continue;
            }
            any = true;
            let x = 16 + (origin_col + dx as i32) * 2;
            let y = 4 + (origin_row + dy as i32) * 2;
            for py in 0..2 {
                for px in 0..2 {
                    put_rgba(image, x + px, y + py, color, 255);
                }
            }
        }
    }
    if !any {
        paint_glyph(image, '?', origin_col, origin_row, color);
    }
}

fn draw_backing(image: &mut Rgba8, base: [u8; 3]) {
    // The isometric tile diamond is a semi-opaque dark tint of the spec
    // colour so bright pixel art reads over any map art and in the palette.
    let rim = mix(base, [24, 24, 34], 190, 255);
    let fill = mix(base, [28, 30, 42], 150, 255);
    for y in 0..SPEC_GLYPH_HEIGHT as i32 {
        for x in 0..SPEC_GLYPH_WIDTH as i32 {
            let dx = ((2 * x + 1) - SPEC_GLYPH_WIDTH as i32).abs();
            let dy = ((2 * y + 1) - SPEC_GLYPH_HEIGHT as i32).abs();
            let metric = dx + 2 * dy;
            if metric > 64 {
                continue;
            }
            if metric >= 60 {
                put_rgba(image, x, y, rim, 224);
            } else if metric >= 55 {
                put_rgba(image, x, y, mix(fill, rim, 110, 255), 196);
            } else {
                put_rgba(image, x, y, fill, 178);
            }
        }
    }
}

fn draw_spec(base: [u8; 3], glyph: SpecGlyph) -> Rgba8 {
    let mut image = Rgba8::filled(SPEC_GLYPH_WIDTH, SPEC_GLYPH_HEIGHT, [0, 0, 0, 0]);
    draw_backing(&mut image, base);

    match glyph {
        SpecGlyph::Wall => paint_icon_rows(&mut image, &WALL_ART),
        SpecGlyph::Chair(ChairFacing::Down) => paint_icon_rows(&mut image, &CHAIR_DOWN_ART),
        SpecGlyph::Chair(ChairFacing::Left) => paint_icon_rows(&mut image, &CHAIR_LEFT_ART),
        SpecGlyph::Chair(ChairFacing::Right) => paint_icon_rows(&mut image, &CHAIR_RIGHT_ART),
        SpecGlyph::Chair(ChairFacing::Up) => paint_icon_rows(&mut image, &CHAIR_UP_ART),
        SpecGlyph::Chair(ChairFacing::DownRight) => {
            paint_icon_rows(&mut image, &CHAIR_DOWN_RIGHT_ART)
        }
        SpecGlyph::Chair(ChairFacing::UpLeft) => paint_icon_rows(&mut image, &CHAIR_UP_LEFT_ART),
        SpecGlyph::Chair(ChairFacing::All) => paint_icon_rows(&mut image, &CHAIR_ALL_ART),
        SpecGlyph::Chest => paint_icon_rows(&mut image, &CHEST_ART),
        SpecGlyph::BankVault => paint_icon_rows(&mut image, &VAULT_ART),
        SpecGlyph::NpcBoundary => paint_icon_rows(&mut image, &BARRIER_ART),
        SpecGlyph::Edge => paint_icon_rows(&mut image, &EDGE_ART),
        SpecGlyph::FakeWall => paint_icon_rows(&mut image, &FAKE_WALL_ART),
        SpecGlyph::Board(number) => {
            paint_icon_rows(&mut image, &BOARD_ART);
            let digit = char::from_digit(u32::from(number), 10).unwrap_or('?');
            paint_glyph(&mut image, digit, 5, 2, [30, 30, 42]);
        }
        SpecGlyph::Jukebox => paint_icon_rows(&mut image, &JUKEBOX_ART),
        SpecGlyph::Jump => paint_icon_rows(&mut image, &JUMP_ART),
        SpecGlyph::Water => paint_icon_rows(&mut image, &WATER_ART),
        SpecGlyph::Arena => paint_icon_rows(&mut image, &ARENA_ART),
        SpecGlyph::AmbientSource => paint_icon_rows(&mut image, &AMBIENT_ART),
        SpecGlyph::TimedSpikes => paint_icon_rows(&mut image, &TIMED_SPIKES_ART),
        SpecGlyph::Spikes => paint_icon_rows(&mut image, &SPIKES_ART),
        SpecGlyph::HiddenSpikes => paint_icon_rows(&mut image, &HIDDEN_SPIKES_ART),
        SpecGlyph::Reserved => paint_icon_rows(&mut image, &RESERVED_ART),
        SpecGlyph::Text(ch) => paint_glyph(&mut image, ch, 5, 2, [255, 255, 255]),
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
            // Reserved values intentionally share one dim placeholder tile, so
            // there are fewer than 37 unique images.
            assert!(seen.len() >= 20, "{preset}: {} unique glyphs", seen.len());
            assert_eq!(spec_name(&schema, 9), "Chest", "{preset}: spec 9 is Chest");
        }
    }

    #[test]
    fn spec_pixel_art_variants_and_semi_opaque_tile_backing() {
        for preset in presets::preset_names() {
            let schema = presets::load_table(preset, "maps").expect("maps schema");
            let mut seen = std::collections::HashSet::new();
            for value in 0..=36i32 {
                let image = spec_bitmap(&schema, value);
                let pixels = image.pixels.as_chunks::<4>().0;
                assert!(
                    pixels
                        .iter()
                        .any(|pixel| { pixel[..3] != [0, 0, 0] && pixel[3] > 0 && pixel[3] < 255 }),
                    "{preset} spec {value} has a semi-opaque tile backing"
                );
                assert!(
                    pixels
                        .iter()
                        .any(|pixel| pixel[..3] != [0, 0, 0] && pixel[3] == 255),
                    "{preset} spec {value} draws opaque pixel art over the backing"
                );
                seen.insert(image.pixels);
            }
            assert!(
                seen.len() >= 30,
                "{preset}: {} unique spec icons",
                seen.len()
            );
            let chair = |value| spec_bitmap(&schema, value).pixels;
            let chairs: std::collections::HashSet<_> = (1..=7).map(chair).collect();
            assert_eq!(chairs.len(), 7, "{preset}: seven distinct chair facings");
            let boards: std::collections::HashSet<_> = (20..=27).map(chair).collect();
            assert_eq!(boards.len(), 8, "{preset}: eight numbered notice boards");
            let spikes: std::collections::HashSet<_> = (34..=36).map(chair).collect();
            assert_eq!(spikes.len(), 3, "{preset}: three distinct spike variants");
            let reserved: std::collections::HashSet<_> = [8, 10, 11, 12, 13, 14, 15, 31]
                .into_iter()
                .map(chair)
                .collect();
            assert_eq!(
                reserved.len(),
                1,
                "{preset}: reserved values share a plain dim icon"
            );
            assert_ne!(
                spec_bitmap(&schema, 8).pixels,
                spec_bitmap(&schema, 0).pixels,
                "{preset}: reserved is not the wall icon"
            );
            assert_ne!(
                spec_bitmap(&schema, 9).pixels,
                spec_bitmap(&schema, 16).pixels,
                "{preset}: chest and bank vault are distinct"
            );
        }
    }

    #[test]
    fn r7_spec_icons_have_three_colour_outlined_silhouettes() {
        let schema = presets::load_table(presets::DEFAULT_PRESET, "maps").expect("maps schema");
        let outline = [30u8, 30, 42];
        for value in 0..=36i32 {
            let style = spec_style(&schema, value);
            let image = spec_bitmap(&schema, value);
            let mut colors = std::collections::BTreeSet::new();
            let mut has_outline = false;
            for pixel in image.pixels.as_chunks::<4>().0 {
                if pixel[3] != 255 || pixel[..3] == [0, 0, 0] {
                    continue;
                }
                let rgb = [pixel[0], pixel[1], pixel[2]];
                if rgb == outline {
                    has_outline = true;
                }
                colors.insert(rgb);
            }
            assert!(
                colors.len() <= 3,
                "spec {value} ({:?}) uses {} opaque colours, at most 3 allowed: {colors:?}",
                style.glyph,
                colors.len()
            );
            assert!(
                has_outline,
                "spec {value} ({:?}) has a one-pixel dark outline",
                style.glyph
            );
            if matches!(style.glyph, SpecGlyph::Reserved) {
                assert!(
                    colors.len() <= 2,
                    "reserved spec {value} is plain gray without a picture: {colors:?}"
                );
            }
        }
    }
}
