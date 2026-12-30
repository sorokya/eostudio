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

/// The built-in tile glyph shapes offered in the schema editor's symbol picker,
/// with their plain-language labels.
pub const BUILTIN_SYMBOLS: &[(&str, &str)] = &[
    ("wall", "Wall"),
    ("chair_down", "Chair down"),
    ("chair_left", "Chair left"),
    ("chair_right", "Chair right"),
    ("chair_up", "Chair up"),
    ("chair_down_right", "Chair down right"),
    ("chair_up_left", "Chair up left"),
    ("chair_all", "Chair all ways"),
    ("chest", "Chest"),
    ("bank_vault", "Bank vault"),
    ("npc_boundary", "NPC boundary"),
    ("edge", "Map edge"),
    ("fake_wall", "Fake wall"),
    ("board1", "Board 1"),
    ("board2", "Board 2"),
    ("board3", "Board 3"),
    ("board4", "Board 4"),
    ("board5", "Board 5"),
    ("board6", "Board 6"),
    ("board7", "Board 7"),
    ("board8", "Board 8"),
    ("jukebox", "Jukebox"),
    ("jump", "Jump"),
    ("water", "Water"),
    ("arena", "Arena"),
    ("ambient_source", "Ambient source"),
    ("timed_spikes", "Timed spikes"),
    ("spikes", "Spikes"),
    ("hidden_spikes", "Hidden spikes"),
];

/// Whether `name` is one of the built-in glyph names drawn by the renderer.
pub fn is_builtin_symbol(name: &str) -> bool {
    BUILTIN_SYMBOLS.iter().any(|(key, _)| *key == name)
}

/// Draws a built-in glyph shape, or a single letter, in `color` using the same
/// 64x32 tile art the map overlay and Specs palette draw.
pub fn symbol_bitmap(color: [u8; 3], glyph: &str) -> Rgba8 {
    draw_spec(color, parse_glyph(glyph))
}

fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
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

const WALL_ART: [&str; 26] = [
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    ".......#####################......",
    "......#ggggggdgggggggdgggggg#.....",
    "......#ggggggdgggggggdgggggg#.....",
    "......#ggggggdgggggggdgggggg#.....",
    "......#ggggggdgggggggdgggggg#.....",
    "......#ggggggdgggggggdgggggg#.....",
    "......#ddddddddddddddddddddd#.....",
    "......#ggggggggggdgggggggggg#.....",
    "......#ggggggggggdgggggggggg#.....",
    "......#ggggggggggdgggggggggg#.....",
    "......#ggggggggggdgggggggggg#.....",
    "......#ddddddddddddddddddddd#.....",
    "......#ggggggdgggggggdgggggg#.....",
    "......#ggggggdgggggggdgggggg#.....",
    "......#ggggggdgggggggdgggggg#.....",
    "......#ggggggdgggggggdgggggg#.....",
    "......#ggggggdgggggggdgggggg#.....",
    ".......#####################......",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
];

const CHAIR_DOWN_ART: [&str; 26] = [
    "..................................",
    "..................................",
    "..........##############..........",
    ".........#TTTTTTTTTTTTTT#.........",
    ".........#TTTTTTTTTTTTTT#.........",
    ".........#TTAAAAAAAAAATT#.........",
    ".........#TTAAAAAAAAAATT#.........",
    ".........#TTAAAAAAAAAATT#.........",
    ".........#TTAAAAAAAAAATT#.........",
    ".........#TTAAAAAAAAAATT#.........",
    ".........#TTAAAAAAAAAATT#.........",
    ".........#TTTTTTTTTTTTTT#.........",
    ".........#TTTTTTTTTTTTTT#.........",
    ".........################.........",
    "........#AAAAAAAAAAAAAAAA#........",
    "........#AAAAAAAAAAAAAAAA#........",
    "........#AAAAAAAAAAAAAAAA#........",
    "........#TTTTTTTTTTTTTTTT#........",
    "........#TTTTTTTTTTTTTTTT#........",
    ".........#NN##########NN#.........",
    ".........#NN#........#NN#.........",
    ".........#NN#........#NN#.........",
    ".........#NN#........#NN#.........",
    "..........##..........##..........",
    "..................................",
    "..................................",
];

const CHAIR_LEFT_ART: [&str; 26] = [
    "..................................",
    "..................................",
    ".....................####.........",
    "....................#TTAA#........",
    "....................#TTAA#........",
    "....................#TTAA#........",
    "....................#TTAA#........",
    "....................#TTAA#........",
    "....................#TTAA#........",
    "....................#TTAA#........",
    "....................#TTAA#........",
    "....................#TTAA#........",
    "....................#TTAA#........",
    ".........############TTAA#........",
    "........#AAAAAAAAAAAAAAAA#........",
    "........#AAAAAAAAAAAAAAAA#........",
    "........#AAAAAAAAAAAAAAAA#........",
    "........#TTTTTTTTTTTTTTTT#........",
    ".........#NN##########NN#.........",
    ".........#NN#........#NN#.........",
    ".........#NN#........#NN#.........",
    ".........#NN#........#NN#.........",
    ".........#NN#........#NN#.........",
    "..........##..........##..........",
    "..................................",
    "..................................",
];

const CHAIR_RIGHT_ART: [&str; 26] = [
    "..................................",
    "..................................",
    ".........####.....................",
    "........#AATT#....................",
    "........#AATT#....................",
    "........#AATT#....................",
    "........#AATT#....................",
    "........#AATT#....................",
    "........#AATT#....................",
    "........#AATT#....................",
    "........#AATT#....................",
    "........#AATT#....................",
    "........#AATT#....................",
    "........#AATT############.........",
    "........#AAAAAAAAAAAAAAAA#........",
    "........#AAAAAAAAAAAAAAAA#........",
    "........#AAAAAAAAAAAAAAAA#........",
    "........#TTTTTTTTTTTTTTTT#........",
    ".........#NN##########NN#.........",
    ".........#NN#........#NN#.........",
    ".........#NN#........#NN#.........",
    ".........#NN#........#NN#.........",
    ".........#NN#........#NN#.........",
    "..........##..........##..........",
    "..................................",
    "..................................",
];

const CHAIR_UP_ART: [&str; 26] = [
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    ".........################.........",
    "........#AAAAAAAAAAAAAAAA#........",
    "........#AAAAAAAAAAAAAAAA#........",
    "........#AAAAAAAAAAAAAAAA#........",
    "........#AAAAAAAAAAAAAAAA#........",
    ".........#TTTTTTTTTTTTTT#.........",
    ".........#TTTTTTTTTTTTTT#.........",
    ".........#TTTNTTNNTTNTTT#.........",
    ".........#TTTNTTNNTTNTTT#.........",
    ".........#TTTNTTNNTTNTTT#.........",
    ".........#TTTNTTNNTTNTTT#.........",
    ".........#TTTNTTNNTTNTTT#.........",
    ".........#TTTNTTNNTTNTTT#.........",
    ".........#TTTTTTTTTTTTTT#.........",
    ".........#TTTTTTTTTTTTTT#.........",
    ".........#NN##########NN#.........",
    ".........#NN#........#NN#.........",
    ".........#NN#........#NN#.........",
    ".........#NN#........#NN#.........",
    ".........#NN#........#NN#.........",
    "..........##..........##..........",
    "..................................",
];

const CHAIR_DOWN_RIGHT_ART: [&str; 26] = [
    "..................................",
    "..................................",
    "..................................",
    "............###########...........",
    "...........#TTTTTTTTTTT#..........",
    "...........#TTTTTTTTTTT#..........",
    "...........#TTTTTTTTTTT#..........",
    "...........#TTTTTTTTTTT#..#.......",
    "...........#TTTTTTTTTTT#.#W#......",
    "............###AAAAA###..#WW#.....",
    "............#AAAAAAAAA#..#WWW#....",
    "...........#AAAAAAAAAAA#.#WWWW#...",
    "...........#AAAAAAAAAAA#.#WWWWW#..",
    "...........#AAAAAAAAAAA#.#WWWW#...",
    "............#AAAAAAAAA#..#WWW#....",
    ".............##AAAAA##...#WW#.....",
    "...............#####.....#W#......",
    "..........................#.......",
    ".............#########............",
    "............#WWWWWWWWW#...........",
    ".............#WWWWWWW#............",
    "..............#WWWWW#.............",
    "...............#WWW#..............",
    "................#W#...............",
    ".................#................",
    "..................................",
];

const CHAIR_UP_LEFT_ART: [&str; 26] = [
    ".................#................",
    "................#W#...............",
    "...............#WWW#..............",
    "..............#WWWWW#.............",
    ".............#WWWWWWW#............",
    "............#WWWWWWWWW#...........",
    ".............#########............",
    "........#.........................",
    ".......#W#.....#####..............",
    "......#WW#...##AAAAA##............",
    ".....#WWW#..#AAAAAAAAA#...........",
    "....#WWWW#.#AAAAAAAAAAA#..........",
    "...#WWWWW#.#AAAAAAAAAAA#..........",
    "....#WWWW#.#AAAAAAAAAAA#..........",
    ".....#WWW#..#AAAAAAAAA#...........",
    "......#WW#..###AAAAA###...........",
    ".......#W#.#TTTTTTTTTTT#..........",
    "........#..#TTTTTTTTTTT#..........",
    "...........#TTTTTTTTTTT#..........",
    "...........#TTTTTTTTTTT#..........",
    "...........#TTTTTTTTTTT#..........",
    "............###########...........",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
];

const CHAIR_ALL_ART: [&str; 26] = [
    ".................#................",
    "................#W#...............",
    "...............#WWW#..............",
    "..............#WWWWW#.............",
    ".............#WWWWWWW#............",
    "..............#######.............",
    "..................................",
    "........#......#####......#.......",
    ".......#W#....#AAAAA#....#W#......",
    "......#WW#...#AAAAAAA#...#WW#.....",
    ".....#WWW#..#AAAAAAAAA#..#WWW#....",
    "....#WWWW#.#TAAAAAAAAAT#.#WWWW#...",
    "...#WWWWW#.#TAAAAAAAAAT#.#WWWWW#..",
    "....#WWWW#.#TTAAAAAAATT#.#WWWW#...",
    ".....#WWW#..#TTAAAAATT#..#WWW#....",
    "......#WW#...#TTTTTTT#...#WW#.....",
    ".......#W#....#TTTTT#....#W#......",
    "........#......#####......#.......",
    "..................................",
    "..............#######.............",
    ".............#WWWWWWW#............",
    "..............#WWWWW#.............",
    "...............#WWW#..............",
    "................#W#...............",
    ".................#................",
    "..................................",
];

const CHEST_ART: [&str; 26] = [
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    ".........#################........",
    "........#TNNTTTTTTTTTTTNNT#.......",
    "........#TNNTTTTTTTTTTTNNT#.......",
    ".......#TTNNTTTTTTTTTTTNNTT#......",
    ".......#TTNNTTTTTTTTTTTNNTT#......",
    "......#TTTNNTTTYYYYYTTTNNTTT#.....",
    "......#NNNNNNNNYYYYYNNNNNNNN#.....",
    "......#TTTNNTTTYY#YYTTTNNTTT#.....",
    "......#TTTNNTTTYY#YYTTTNNTTT#.....",
    "......#TTTNNTTTYYYYYTTTNNTTT#.....",
    "......#TTTNNTTTTTTTTTTTNNTTT#.....",
    "......#TTTNNTTTTTTTTTTTNNTTT#.....",
    "......#TTTNNTTTTTTTTTTTNNTTT#.....",
    "......#TTTNNTTTTTTTTTTTNNTTT#.....",
    "......#TTTNNTTTTTTTTTTTNNTTT#.....",
    "......#TTTNNTTTTTTTTTTTNNTTT#.....",
    "......#TTTNNTTTTTTTTTTTNNTTT#.....",
    ".......#####################......",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
];

const VAULT_ART: [&str; 26] = [
    "..................................",
    ".......#####################......",
    "......#ggggggggggggggggggggg#.....",
    "......#ggggggggggggggggggggg#.....",
    "......#gglllllllllllllllllgg#.....",
    "......#gglllllllllllllllllgg#.....",
    "......###lllllllldllllllllgg#.....",
    "......###lllllldddddllllllgg#.....",
    "......###lllldddldldddllllgg#.....",
    "......#gglllldllldllldllllgg#.....",
    "......#gglllddllldlllddlllgg#.....",
    "......#ggllldlll###llldlllgg#.....",
    "......#ggllddddd###dddddllgg#.....",
    "......#ggllldlll###llldlllgg#.....",
    "......#gglllddllldlllddlllgg#.....",
    "......#gglllldllldllldllllgg#.....",
    "......###lllldddldldddllllgg#.....",
    "......###lllllldddddllllllgg#.....",
    "......###lllllllldllllllllgg#.....",
    "......#gglllllllllllllllllgg#.....",
    "......#gglllllllllllllllllgg#.....",
    "......#ggggggggggggggggggggg#.....",
    "......#ggggggggggggggggggggg#.....",
    ".......#####################......",
    "..................................",
    "..................................",
];

const BARRIER_ART: [&str; 26] = [
    "..................................",
    "..................................",
    "..........###.......####..........",
    ".........#AAA#.....#RRRR#.........",
    "........#AAAAA#....#RRRR#.........",
    ".......#AAAAAAA#...#RRRR#.........",
    ".......#AAAAAAA#...#RRRR#.........",
    ".......#AAAAAAA#...#WWWW#.........",
    "........#AAAAA#....#WWWW#.........",
    ".........#AAA#.....#WWWW#.........",
    "........#######....#RRRR#.........",
    ".......#BBBBBBB#...#RRRR#.........",
    "......#BBBBBBBBB#..#RRRR#.........",
    ".....#BBBBBBBBBBB#.#RRRR#.........",
    ".....#BBBBBBBBBBB#.#WWWW#.........",
    ".....#BBBBBBBBBBB#.#WWWW#.........",
    ".....#BBBBBBBBBBB#.#WWWW#.........",
    ".....#BBBBBBBBBBB#.#RRRR#.........",
    ".....#BBBBBBBBBBB#.#RRRR#.........",
    ".....#BBBBBBBBBBB#.#RRRR#.........",
    ".....#BBBBBBBBBBB#.#RRRR#.........",
    "......###########..#RRRR#.........",
    "....................####..........",
    "..................................",
    "..................................",
    "..................................",
];

const EDGE_ART: [&str; 26] = [
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "....#####...#####...#####...####..",
    "...#WWWWW#.#WWWWW#.#WWWWW#.#WWWW#.",
    "...#WWWWW#.#WWWWW#.#WWWWW#.#WWWW#.",
    "...#WWWWW#.#WWWWW#.#WWWWW#.#WWWW#.",
    "....#####...#####...#####...####..",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
];

const FAKE_WALL_ART: [&str; 26] = [
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    ".......#####################......",
    "......#ggggdgggggggggggdgggg#.....",
    "......#ggggdgggggggggggdgggg#.....",
    "......#ggggdgggggggggggdgggg#.....",
    "......#ggggdggg#####gggdgggg#.....",
    "......#ggggdgg##bbb##ggdgggg#.....",
    "......#ddddddd#bbbbb#ddddddd#.....",
    "......#gggggg#bbbbbbb#gggggg#.....",
    "......#gggggg#bbbbbbb#gggggg#.....",
    "......#gggggg#bbbbbbb#gggggg#.....",
    "......#gggggg#bbbbbbb#gggggg#.....",
    "......#dddddd#bbbbbbb#dddddd#.....",
    "......#ggggdg#bbbbbbb#gdgggg#.....",
    "......#ggggdg#bbbbbbb#gdgggg#.....",
    "......#ggggdg#bbbbbbb#gdgggg#.....",
    "......#ggggdg#bbbbbbb#gdgggg#.....",
    "......#ggggdg#bbbbbbb#gdgggg#.....",
    ".......#####################......",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
];

const JUKEBOX_ART: [&str; 26] = [
    "..................................",
    ".......................###........",
    ".................######PPP#.......",
    ".............####PPPPPPPPP#.......",
    "............#PPPPPPPPPPPPP#.......",
    "............#PPPPPPPPPPPPP#.......",
    "............#PPPPPPPPPPPPP#.......",
    "............#PPPPPPPPP##PP#.......",
    "............#PPP######.#PP#.......",
    "............#PP#.......#PP#.......",
    "............#PP#.......#PP#.......",
    "............#PP#.......#PP#.......",
    "............#PP#.......#PP#.......",
    "............#PP#.....###PP#.......",
    "............#PP#...##PPPPP#.......",
    "..........###PP#..#PPPPPPP#.......",
    "........##PPPPP#..#PPPPPPP#.......",
    ".......#PPPPPPP#..#PPPPPPP#.......",
    ".......#PPPPPPP#...##PPP##........",
    ".......#PPPPPPP#.....###..........",
    "........##PPP##...................",
    "..........###.....................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
];

const JUMP_ART: [&str; 26] = [
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    ".............#######..............",
    "...........##JJJJJJJ##............",
    "..........#JJJJJJJJJJJ#...........",
    ".........#JJJJJJJJJJJJJ#..........",
    "........#JJJJJJJJJJJJJJJ#.........",
    ".......#JJJJJ######JJJJJ#.........",
    ".......#JJJJJ#.....#JJJJJ#........",
    "......#JJJJJ#.....###JJJJ#####....",
    "......#JJJJ#.....#JJJJJJJJJJJJ#...",
    ".....#JJJJ#.......#JJJJJJJJJJ#....",
    ".....#JJJJ#.......#JJJJJJJJJJ#....",
    ".....#JJJJ#........#JJJJJJJJ#.....",
    ".....#JJJJ#.........#JJJJJJ#......",
    ".....#JJJJ#.........#JJJJJ#.......",
    ".....#JJJJ#..........#JJJJ#.......",
    ".....#JJJ#...........#JJJ#........",
    "......###.............#J#.........",
    ".......................#..........",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
];

const WATER_ART: [&str; 26] = [
    "..................................",
    "..................................",
    "..................................",
    "........####........####..........",
    ".......#CCCC#......#CCCC#.........",
    "......#CCCCCC#....#CCCCCC#........",
    ".....#CCCCCCCC####CCCCCCCC####....",
    "....#CCC####CCCCCCCC####CCCCCC#...",
    "...#CCC#....#CCCCCC#....#CCCCCC#..",
    "....#C#.####.#CCCC#.####.#CCCC#...",
    ".....#.#BBBB#.####.#BBBB#.####....",
    "......#BBBBBB#....#BBBBBB#........",
    ".....#BBBBBBBB####BBBBBBBB####....",
    "....#BBB####BBBBBBBB####BBBBBB#...",
    "...#BBB#....#BBBBBB#....#BBBBBB#..",
    "....#B#.####.#BBBB#.####.#BBBB#...",
    ".....#.#CCCC#.####.#CCCC#.####....",
    "......#CCCCCC#....#CCCCCC#........",
    ".....#CCCCCCCC####CCCCCCCC####....",
    "....#CCC####CCCCCCCC####CCCCCC#...",
    "...#CCC#....#CCCCCC#....#CCCCCC#..",
    "....#C#......#CCCC#......#CCCC#...",
    ".....#........####........####....",
    "..................................",
    "..................................",
    "..................................",
];

const ARENA_ART: [&str; 26] = [
    "..................................",
    "........#.................#.......",
    ".......#l#...............#l#......",
    "......#lll#.............#lll#.....",
    ".......#lll#...........#lll#......",
    "........#lll#.........#lll#.......",
    ".........#lll#.......#lll#........",
    "..........#lll#.....#lll#.........",
    "...........#lll#...#lll#..........",
    "............#lll#.#lll#...........",
    ".............#lll#lll#............",
    "..............#lllll#.............",
    "........#......#lll#......#.......",
    ".......#Y#....#lllll#....#Y#......",
    "......#YYY#..#lll#lll#..#YYY#.....",
    ".......#YYY##lll#.#lll##YYY#......",
    "........#YYYlll#...#lllYYY#.......",
    ".........#NYYl#.....#lYYN#........",
    "........#NNNYY#.....#YYNNN#.......",
    ".......#NNN#YYY#...#YYY#NNN#......",
    "......#NNN#.#Y#.....#Y#.#NNN#.....",
    ".....#NNN#...#.......#...#NNN#....",
    "......#N#.................#N#.....",
    ".......#...................#......",
    "..................................",
    "..................................",
];

const AMBIENT_ART: [&str; 26] = [
    "..................................",
    "..................................",
    "..................................",
    "................#.................",
    "...............#W#................",
    "..............#WW#.....##.........",
    ".............#WWW#....#YY#........",
    "............#WWWW#....#YYY#.......",
    "...........#WWWWW#.##..#YYY#......",
    ".....######WWWWWW##YY#..#YYY#.....",
    "....#WWWWWWWWWWWW#.#YY#..#YY#.....",
    "....#WWWWWWWWWWWW#..#YY#.#YY#.....",
    "....#WWWWWWWWWWWW#..#YY#.#YY#.....",
    "....#WWWWWWWWWWWW#..#YY#.#YY#.....",
    "....#WWWWWWWWWWWW#..#YY#.#YY#.....",
    "....#WWWWWWWWWWWW#.#YY#..#YY#.....",
    ".....######WWWWWW##YY#..#YYY#.....",
    "...........#WWWWW#.##..#YYY#......",
    "............#WWWW#....#YYY#.......",
    ".............#WWW#....#YY#........",
    "..............#WW#.....##.........",
    "...............#W#................",
    "................#.................",
    "..................................",
    "..................................",
    "..................................",
];

const TIMED_SPIKES_ART: [&str; 26] = [
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "...............#......#####.......",
    "..............#g#...##WWWWW##.....",
    "..............#g#..#WWWWWWWWW#....",
    ".......#......#g#.#WWWWW#WWWWW#...",
    "......#g#....#lgg##WWWWW#WWWWW#...",
    "......#g#....#lgg#WWWWWW#WWWWWW#..",
    ".....#lgg#...#lgg#WWWWWW#WWWWWW#..",
    ".....#lgg#..#llgggWWWWWW###WWWW#..",
    ".....#lgg#..#lllggWWWWWWW###WWW#..",
    "....#llggg#.#lllggWWWWWWWWWWWWW#..",
    "....#lllgg#.#lllgg#WWWWWWWWWWW#...",
    "....#lllgg##llllgggWWWWWWWWWWW#...",
    "...#llllggg#llllggg#WWWWWWWWW#....",
    "...#llllggg#llllggg###WWWWW##.....",
    "...#llllggg#llllggg#..#####.......",
    "..#lllllggggllllgggg#.............",
    "..#lllllggggllllgggg###########...",
    "..#dddddddddddddddddddddddddddd#..",
    "..#dddddddddddddddddddddddddddd#..",
    "...############################...",
    "..................................",
    "..................................",
];

const SPIKES_ART: [&str; 26] = [
    "..................................",
    "..................................",
    ".................#................",
    "................#g#...............",
    "................#g#...............",
    "........#.......#g#.......#.......",
    ".......#g#.....#lgg#.....#g#......",
    ".......#g#.....#lgg#.....#g#......",
    "......#lgg#....#lgg#....#lgg#.....",
    "......#lgg#....#lgg#....#lgg#.....",
    "......#lgg#...#llggg#...#lgg#.....",
    "......#lgg#...#lllgg#...#lgg#.....",
    ".....#lllgg#..#lllgg#..#lllgg#....",
    ".....#lllgg#..#lllgg#..#lllgg#....",
    ".....#lllgg#.#llllggg#.#lllgg#....",
    "....#llllggg##llllggg##llllggg#...",
    "....#llllggg##llllggg##llllggg#...",
    "....#llllggg##llllggg##llllggg#...",
    "....#llllggg##llllggg##llllggg#...",
    "...#lllllgggglllllgggglllllgggg#..",
    "...#lllllgggglllllgggglllllgggg#..",
    "...#ddddddddddddddddddddddddddd#..",
    "...#ddddddddddddddddddddddddddd#..",
    "....###########################...",
    "..................................",
    "..................................",
];

const HIDDEN_SPIKES_ART: [&str; 26] = [
    "..................................",
    "..................................",
    ".................#................",
    "................#W#...............",
    "...............#WW#...............",
    "................##W#..............",
    ".......###.....#WWW#.....###......",
    "......#WWW#....#WWW#....#WWW#.....",
    "......#WWW#...#WW###....#WWW#.....",
    "......##WW#....##.#W#...##WW#.....",
    ".....#W####...#W##WW#..#W####.....",
    ".....#WW#WW#..#WW#WW#..#WW#WW#....",
    ".....#WW#WW#.#WW#.###..#WW#WW#....",
    ".....###.#W#..##..#WW#.###.#W#....",
    "....#WW#..##.#WW#.#WW##WW#..##....",
    "....#WW#.#WW##WW#.#WW##WW#.#WW#...",
    "....#WW#.#WW##W#...####WW#.#WW#...",
    "....###...#WW##....#WW###...#WW#..",
    "...#WW#....##WW#...#WWWW#....##...",
    "...#WW#...#WWWW#...#WWWW#...#WW#..",
    "...#W#######WW########W#######W#..",
    "...#ddddddddddddddddddddddddddd#..",
    "...#ddddddddddddddddddddddddddd#..",
    "....###########################...",
    "..................................",
    "..................................",
];

const RESERVED_ART: [&str; 26] = [
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    ".................#................",
    "...............##g##..............",
    ".............##ggggg##............",
    "...........##ggggggggg##..........",
    ".........##ggggggggggggg##........",
    "........#ggggggggggggggggg#.......",
    ".........##ggggggggggggg##........",
    "...........##ggggggggg##..........",
    ".............##ggggg##............",
    "...............##g##..............",
    ".................#................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
    "..................................",
];

/// Tile position of the native 34x26 spec drawings inside the 64x32 tile.
const ICON_X: i32 = 15;
const ICON_Y: i32 = 3;

fn put_rgba(image: &mut Rgba8, x: i32, y: i32, color: [u8; 3], alpha: u8) {
    if x < 0 || y < 0 || x >= image.width as i32 || y >= image.height as i32 {
        return;
    }
    image.set_pixel(x as u32, y as u32, [color[0], color[1], color[2], alpha]);
}

/// The fixed palette shared with the finished spec drawings. Only letters the
/// drawings (and notice-board numbers) use are kept.
fn icon_rgb(ch: u8) -> Option<[u8; 3]> {
    Some(match ch {
        b'#' => [30, 30, 42],
        b'W' => [255, 255, 255],
        b'l' => [216, 216, 208],
        b'g' => [158, 158, 158],
        b'd' => [104, 104, 112],
        b'T' => [216, 176, 120],
        b'A' => [240, 216, 168],
        b'N' => [122, 74, 32],
        b'B' => [60, 120, 200],
        b'C' => [200, 224, 248],
        b'Y' => [240, 200, 56],
        b'R' => [200, 48, 48],
        b'P' => [184, 144, 240],
        b'J' => [80, 200, 192],
        b'b' => [64, 96, 160],
        _ => return None,
    })
}

/// Draws one native 34x26 icon at x=15, y=3 of the 64x32 tile.
fn paint_icon_rows(image: &mut Rgba8, rows: &[&str; 26]) {
    for (row, text) in rows.iter().enumerate() {
        for (col, ch) in text.bytes().enumerate() {
            let Some(color) = icon_rgb(ch) else {
                continue;
            };
            put_rgba(image, ICON_X + col as i32, ICON_Y + row as i32, color, 255);
        }
    }
}

/// 5x9 dark digit glyphs used on the numbered notice boards.
fn digit_rows(ch: char) -> [&'static str; 9] {
    match ch {
        '0' => [
            "01110", "10001", "10001", "10011", "10101", "11001", "10001", "10001", "01110",
        ],
        '1' => [
            "00100", "01100", "00100", "00100", "00100", "00100", "00100", "00100", "01110",
        ],
        '2' => [
            "01110", "10001", "00001", "00010", "00100", "01000", "10000", "10000", "11111",
        ],
        '3' => [
            "11110", "00001", "00001", "01110", "00001", "00001", "00001", "00001", "11110",
        ],
        '4' => [
            "00010", "00110", "01010", "10010", "10010", "11111", "00010", "00010", "00010",
        ],
        '5' => [
            "11111", "10000", "10000", "11110", "00001", "00001", "00001", "10001", "01110",
        ],
        '6' => [
            "00110", "01000", "10000", "11110", "10001", "10001", "10001", "10001", "01110",
        ],
        '7' => [
            "11111", "00001", "00010", "00010", "00100", "00100", "01000", "01000", "01000",
        ],
        '8' => [
            "01110", "10001", "10001", "01110", "10001", "10001", "10001", "10001", "01110",
        ],
        '9' => [
            "01110", "10001", "10001", "01111", "00001", "00010", "00110", "01100", "11000",
        ],
        _ => [
            "01110", "10001", "00001", "00010", "00100", "00000", "00100", "00000", "00100",
        ],
    }
}

fn paint_digit(image: &mut Rgba8, ch: char, x: i32, y: i32, color: [u8; 3]) {
    let rows = digit_rows(ch);
    for (dy, row) in rows.iter().enumerate() {
        for (dx, bit) in row.bytes().enumerate() {
            if bit == b'1' {
                put_rgba(image, x + dx as i32, y + dy as i32, color, 255);
            }
        }
    }
}

fn paint_glyph(image: &mut Rgba8, ch: char, x: i32, y: i32, color: [u8; 3]) {
    paint_digit(image, ch, x, y, color);
}

/// Draws a 21x16 notice board (outline `#`, frame `N`, face `T`, two short
/// legs `N`) with its 5x9 dark number, centred on the tile.
fn draw_notice_board(image: &mut Rgba8, number: u8) {
    const BOARD_W: i32 = 21;
    const BOARD_X: i32 = (SPEC_GLYPH_WIDTH as i32 - BOARD_W) / 2;
    const BOARD_Y: i32 = (SPEC_GLYPH_HEIGHT as i32 - 16) / 2;
    let dark = [30u8, 30, 42];
    let frame = icon_rgb(b'N').unwrap_or([122, 74, 32]);
    let face = icon_rgb(b'T').unwrap_or([216, 176, 120]);
    for y in 0..13i32 {
        for x in 0..BOARD_W {
            let color = if y == 0 || y == 12 || x == 0 || x == BOARD_W - 1 {
                dark
            } else if y == 1 || y == 11 || x == 1 || x == BOARD_W - 2 {
                frame
            } else {
                face
            };
            put_rgba(image, BOARD_X + x, BOARD_Y + y, color, 255);
        }
    }
    // Two short N legs with a dark outline.
    for y in 13..16i32 {
        for (x0, x1) in [(4, 6), (14, 16)] {
            for x in x0..=x1 {
                let color = if x == x0 || x == x1 { dark } else { frame };
                put_rgba(image, BOARD_X + x, BOARD_Y + y, color, 255);
            }
        }
    }
    // 5x9 number, dark, centred in the 17-wide face (rows 2..=10).
    let digit = char::from_digit(u32::from(number), 10).unwrap_or('?');
    paint_digit(image, digit, BOARD_X + 8, BOARD_Y + 2, dark);
}

fn mix(a: [u8; 3], b: [u8; 3], num: u32, den: u32) -> [u8; 3] {
    let blend = |x: u8, y: u8| -> u8 {
        let x = u32::from(x) * (den - num) + u32::from(y) * num;
        u8::try_from(x / den).unwrap_or(255)
    };
    [blend(a[0], b[0]), blend(a[1], b[1]), blend(a[2], b[2])]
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
        SpecGlyph::Board(number) => draw_notice_board(&mut image, number),
        SpecGlyph::Jukebox => paint_icon_rows(&mut image, &JUKEBOX_ART),
        SpecGlyph::Jump => paint_icon_rows(&mut image, &JUMP_ART),
        SpecGlyph::Water => paint_icon_rows(&mut image, &WATER_ART),
        SpecGlyph::Arena => paint_icon_rows(&mut image, &ARENA_ART),
        SpecGlyph::AmbientSource => paint_icon_rows(&mut image, &AMBIENT_ART),
        SpecGlyph::TimedSpikes => paint_icon_rows(&mut image, &TIMED_SPIKES_ART),
        SpecGlyph::Spikes => paint_icon_rows(&mut image, &SPIKES_ART),
        SpecGlyph::HiddenSpikes => paint_icon_rows(&mut image, &HIDDEN_SPIKES_ART),
        SpecGlyph::Reserved => paint_icon_rows(&mut image, &RESERVED_ART),
        SpecGlyph::Text(ch) => paint_glyph(&mut image, ch, 29, 11, [255, 255, 255]),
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
    fn r7_finished_spec_icon_drawings_are_34_by_26_palette_rows() {
        let arts: [(&str, &[&str; 26]); 22] = [
            ("wall", &WALL_ART),
            ("chair_down", &CHAIR_DOWN_ART),
            ("chair_left", &CHAIR_LEFT_ART),
            ("chair_right", &CHAIR_RIGHT_ART),
            ("chair_up", &CHAIR_UP_ART),
            ("chair_down_right", &CHAIR_DOWN_RIGHT_ART),
            ("chair_up_left", &CHAIR_UP_LEFT_ART),
            ("chair_all", &CHAIR_ALL_ART),
            ("chest", &CHEST_ART),
            ("bank_vault", &VAULT_ART),
            ("npc_boundary", &BARRIER_ART),
            ("edge", &EDGE_ART),
            ("fake_wall", &FAKE_WALL_ART),
            ("jukebox", &JUKEBOX_ART),
            ("jump", &JUMP_ART),
            ("water", &WATER_ART),
            ("arena", &ARENA_ART),
            ("ambient_source", &AMBIENT_ART),
            ("timed_spikes", &TIMED_SPIKES_ART),
            ("spikes", &SPIKES_ART),
            ("hidden_spikes", &HIDDEN_SPIKES_ART),
            ("reserved", &RESERVED_ART),
        ];
        let palette: std::collections::BTreeSet<u8> = b"#WlgdTANBCYRPJb".iter().copied().collect();
        for (name, rows) in arts {
            assert_eq!(rows.len(), 26, "{name} has 26 rows");
            for (index, row) in rows.iter().enumerate() {
                assert_eq!(
                    row.chars().count(),
                    34,
                    "{name} row {index} is 34 characters"
                );
                for ch in row.bytes() {
                    assert!(
                        ch == b'.' || palette.contains(&ch),
                        "{name} row {index} uses only palette letters: {:?}",
                        ch as char
                    );
                }
            }
        }
    }

    #[test]
    fn r7_finished_spec_icons_all_differ_and_render_in_place() {
        let schema = presets::load_table(presets::DEFAULT_PRESET, "maps").expect("maps schema");
        let reserved = [8, 10, 11, 12, 13, 14, 15, 31];
        let mut images: std::collections::BTreeMap<Vec<u8>, i32> =
            std::collections::BTreeMap::new();
        for value in 0..=36i32 {
            if !reserved.contains(&value) {
                let image = spec_bitmap(&schema, value);
                assert!(
                    images.insert(image.pixels, value).is_none(),
                    "spec {value} has its own drawing"
                );
            }
        }
        let reserved_image = spec_bitmap(&schema, reserved[0]);
        for value in &reserved[1..] {
            assert_eq!(
                spec_bitmap(&schema, *value).pixels,
                reserved_image.pixels,
                "reserved spec {value} shares the plain reserved icon"
            );
        }
        assert_eq!(images.len(), 29, "29 non-reserved icons");
        let board_colors: std::collections::BTreeSet<Vec<u8>> = (20..=27)
            .map(|value| spec_bitmap(&schema, value).pixels)
            .collect();
        assert_eq!(board_colors.len(), 8, "boards 1 to 8 differ");
        // A native icon pixel begins at x=15, y=3 (not doubled): the wall's
        // top-left dark outline pixel is at (15+7, 3+4).
        let wall = spec_bitmap(&schema, 0);
        assert_eq!(wall.pixel(22, 7), Some([30, 30, 42, 255]));
        assert_eq!(wall.pixel(15, 3), Some([0, 0, 0, 0]));
    }

    #[test]
    fn bad_tile_color_and_glyph_fall_back_without_panicking() {
        let mut schema = presets::load_table(presets::DEFAULT_PRESET, "maps").expect("maps schema");
        let definition = schema.enums.get_mut("TileSpec").expect("TileSpec");
        let attrs = definition.attrs.get_mut("wall").expect("wall attrs");
        attrs.insert(
            "color".to_owned(),
            eostudio_core::schema::EnumAttrValue::String("#ééa".to_owned()),
        );
        attrs.insert(
            "glyph".to_owned(),
            eostudio_core::schema::EnumAttrValue::String("not a glyph!".to_owned()),
        );
        let style = spec_style(&schema, 0);
        assert_eq!(style.color, [140, 140, 140]);
        assert_eq!(style.glyph, SpecGlyph::Reserved);
        let _ = spec_bitmap(&schema, 0);
    }

    #[test]
    fn r7_spec_icons_use_finished_palette() {
        let schema = presets::load_table(presets::DEFAULT_PRESET, "maps").expect("maps schema");
        let has_color = |value: i32, rgb: [u8; 3]| {
            spec_bitmap(&schema, value)
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[..3] == rgb && pixel[3] == 255)
        };
        assert!(
            has_color(28, [184, 144, 240]),
            "jukebox uses the finished native palette (P = 184,144,240)"
        );
        assert!(
            has_color(29, [80, 200, 192]),
            "jump uses the finished native palette (J = 80,200,192)"
        );
    }
}
