//! Original 16x16 generic table icons (M3 A2).
//!
//! Records in tables without a `graphic:<file>` role (and records whose
//! graphic value is 0) need an icon. These are simple pixel-art glyphs authored
//! here in code; no game art or third-party art is copied. Every icon is
//! 16x16 RGBA.

use bevel::Image;

/// Size of every generic table icon, in pixels.
pub const TABLE_ICON_SIZE: u32 = 16;

const TRANSPARENT: [u8; 4] = [0, 0, 0, 0];

fn color(ch: u8) -> [u8; 4] {
    match ch {
        b'#' => [0x1b, 0x1b, 0x2f, 0xff],
        b'w' => [0xf4, 0xf4, 0xe8, 0xff],
        b'g' => [0x9a, 0x9a, 0xa8, 0xff],
        b'l' => [0xc8, 0xc8, 0xd4, 0xff],
        b'r' => [0xb0, 0x30, 0x30, 0xff],
        b'o' => [0xd8, 0x78, 0x28, 0xff],
        b'y' => [0xf0, 0xd0, 0x48, 0xff],
        b'G' => [0x38, 0xa0, 0x48, 0xff],
        b'b' => [0x30, 0x60, 0xc0, 0xff],
        b'c' => [0x78, 0xb0, 0xe8, 0xff],
        b'n' => [0x80, 0x50, 0x28, 0xff],
        b'N' => [0x50, 0x30, 0x18, 0xff],
        b's' => [0xe8, 0xb8, 0x90, 0xff],
        _ => TRANSPARENT,
    }
}

fn from_rows(rows: &[&str; 16]) -> Image {
    let side = TABLE_ICON_SIZE as usize;
    let mut pixels = vec![0u8; side * side * 4];
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.bytes().enumerate().take(side) {
            if ch == b'.' {
                continue;
            }
            let at = (y * side + x) * 4;
            pixels[at..at + 4].copy_from_slice(&color(ch));
        }
    }
    Image::from_rgba(TABLE_ICON_SIZE, TABLE_ICON_SIZE, pixels)
        .expect("a 16x16 RGBA icon always has 1024 bytes")
}

const ITEMS: [&str; 16] = [
    "................",
    ".............g..",
    "............gg..",
    "...........lgg..",
    "..........lgg...",
    ".........lgg....",
    "........lgg.....",
    ".......lgg......",
    "......lgg.......",
    ".....lgg........",
    "....lgg.........",
    "...oyy..........",
    "..yyy...........",
    ".yyy............",
    "..y.............",
    "................",
];

const NPCS: [&str; 16] = [
    "................",
    ".....####.......",
    "....#ssss#......",
    "....#ssss#......",
    "....#s##s#......",
    "....#ssss#......",
    ".....####.......",
    "....#bbbb#......",
    "...##bbbb##.....",
    "..#b#bbbb#b#....",
    "..#b#bbbb#b#....",
    "..#b#bbbb#b#....",
    "..#b##bb##b#....",
    "...##....##.....",
    "................",
    "................",
];

const SPELLS: [&str; 16] = [
    "................",
    ".......yy.......",
    ".......yy.......",
    "......yyyy......",
    "..y..yyyyyy..y..",
    "..yyyyyyyyyyyy..",
    "...yyyyyyyyyy...",
    "....yyyyyyyy....",
    ".....yyyyyy.....",
    "....yyyyyyyy....",
    "...yyyyyyyyyy...",
    "..yyyyy..yyyyy..",
    "..yyy......yyy..",
    "................",
    "................",
    "................",
];

const CLASSES: [&str; 16] = [
    "................",
    "..############..",
    "..#wwwwwwwwww#..",
    "..#wbbbbbbbbw#..",
    "..#wwwwwwwwww#..",
    "..#wbbbbbbbbw#..",
    "..#wwwwwwwwww#..",
    "..#wbbbbbbbbw#..",
    "..#wwwwwwwwww#..",
    "..#wbbbbbbbbw#..",
    "..#wwwwwwwwww#..",
    "..#wwwwwwwwww#..",
    "..############..",
    "...rrrrrrrrrr...",
    "....rrrrrrrr....",
    "................",
];

const SHOPS: [&str; 16] = [
    "................",
    ".......yy.......",
    "......yyyy......",
    ".....yy..yy.....",
    "....yyyyyyyy....",
    "...yy######yy...",
    "..yy#yyyyyy#yy..",
    "..y#yy#yy#yy#y..",
    "..y#yy#yy#yy#y..",
    "..y#yyyyyyyy#y..",
    "..yy#yyyyyy#yy..",
    "...yy######yy...",
    "....yyyyyyyy....",
    "................",
    "................",
    "................",
];

const SKILL_MASTERS: [&str; 16] = [
    "................",
    "..############..",
    "..#wwwwwwwwww#..",
    "..#wwsssssssw#..",
    "..#wws####sww#..",
    "..#wws#yy#sww#..",
    "..#wws#yy#sww#..",
    "..#wws####sww#..",
    "..#wwsssssssw#..",
    "..#wwwwwwwwww#..",
    "..#wwwwwwwwww#..",
    "..############..",
    "....rr....rr....",
    "....rr....rr....",
    "................",
    "................",
];

const DROPS: [&str; 16] = [
    "................",
    ".....gg..gg.....",
    "....g..gg..g....",
    ".....gggggg.....",
    "....nnnnnnnn....",
    "...nNnnnnnnNn...",
    "...nNnnyynnNn...",
    "...nNnnyynnNn...",
    "...nNnnnnnnNn...",
    "...nNnnnnnnNn...",
    "...nNnnnnnnNn...",
    "....nnnnnnnn....",
    ".....NNNNNN.....",
    "................",
    "................",
    "................",
];

const INNS: [&str; 16] = [
    "................",
    ".......rr.......",
    "......rrrr......",
    ".....rrrrrr.....",
    "....rrrrrrrr....",
    "...rrrrrrrrrr...",
    "..rrrrrrrrrrrr..",
    "..wwwwwwwwwwww..",
    "..wwwwwwwwwwww..",
    "..wwbbwwwwbbww..",
    "..wwbbwwwwbbww..",
    "..wwbbwwwwbbww..",
    "..wwbbwwwwbbww..",
    "..wwbbwwwwbbww..",
    "..wwwwwwwwwwww..",
    "................",
];

const TALK: [&str; 16] = [
    "................",
    "...##########...",
    "..#wwwwwwwwww#..",
    "..#wwwwwwwwww#..",
    "..#ww##ww##ww#..",
    "..#wwwwwwwwww#..",
    "..#wwwwwwwwww#..",
    "..#wwwwwwwwww#..",
    "...#wwwwwwww#...",
    "....#wwwwww#....",
    ".....#wwww#.....",
    ".....#www#......",
    ".....#w#........",
    ".....##.........",
    "................",
    "................",
];

const MAPS: [&str; 16] = [
    "................",
    "..GGGGGGgggggg..",
    "..GGGGGGgggggg..",
    "..GGbbGGgggggg..",
    "..GGbbGGgggggg..",
    "..GGGGGGgggggg..",
    "..GGGGGGgggggg..",
    "..GGGGGGgggggg..",
    "..GGGGGGgggggg..",
    "..GGGGGGgggggg..",
    "..GGGGGGgggggg..",
    "..GGGGGGgggggg..",
    "..GGGGGGgggggg..",
    "..GGGGGGgggggg..",
    "................",
    "................",
];

const QUESTS: [&str; 16] = [
    "................",
    "..############..",
    "..#wwwwwwwwww#..",
    "..#wwwwrrwwww#..",
    "..#wwwwrrwwww#..",
    "..#wwwwrrwwww#..",
    "..#wwwwrrwwww#..",
    "..#wwwwrrwwww#..",
    "..#wwwwwwwwww#..",
    "..#wwwwrrwwww#..",
    "..#wwwwwwwwww#..",
    "..#wwwwwwwwww#..",
    "..############..",
    "....rr....rr....",
    "....rr....rr....",
    "................",
];

const GRAPHICS: [&str; 16] = [
    "................",
    "..############..",
    "..#cccccccccc#..",
    "..#ccccyycccc#..",
    "..#ccccyycccc#..",
    "..#cccccccccc#..",
    "..#ccGGggGGcc#..",
    "..#cGGggggGGc#..",
    "..#GGggggggGG#..",
    "..#GggggggggG#..",
    "..#gggggggggg#..",
    "..#gggggggggg#..",
    "..############..",
    "................",
    "................",
    "................",
];

const DEFAULT: [&str; 16] = [
    "................",
    "..############..",
    "..#wwwwwwwwww#..",
    "..#wggwggwggw#..",
    "..#wwwwwwwwww#..",
    "..#wggwggwggw#..",
    "..#wwwwwwwwww#..",
    "..#wggwggwggw#..",
    "..#wwwwwwwwww#..",
    "..#wggwggwggw#..",
    "..#wwwwwwwwww#..",
    "..#wwwwwwwwww#..",
    "..############..",
    "................",
    "................",
    "................",
];

/// Returns the original 16x16 generic icon for `table`.
///
/// Known tables get a distinct glyph; unknown tables get the default document
/// icon. The table names match the project format (`items`, `npcs`, `spells`,
/// `classes`, `shops`, `skill_masters`, `drops`, `inns`, `talk`, `maps`,
/// `quests`, plus `graphics`/`gfx`).
pub fn table_icon(table: &str) -> Image {
    let rows = match table {
        "items" => &ITEMS,
        "npcs" => &NPCS,
        "spells" => &SPELLS,
        "classes" => &CLASSES,
        "shops" => &SHOPS,
        "skill_masters" => &SKILL_MASTERS,
        "drops" => &DROPS,
        "inns" => &INNS,
        "talk" => &TALK,
        "maps" => &MAPS,
        "quests" => &QUESTS,
        "graphics" | "gfx" => &GRAPHICS,
        _ => &DEFAULT,
    };
    from_rows(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLES: &[&str] = &[
        "items",
        "npcs",
        "spells",
        "classes",
        "shops",
        "skill_masters",
        "drops",
        "inns",
        "talk",
        "maps",
        "quests",
        "graphics",
    ];

    #[test]
    fn all_rows_are_sixteen_characters() {
        fn check(rows: &[&str; 16], name: &str) {
            for (y, row) in rows.iter().enumerate() {
                assert_eq!(row.len(), 16, "{name} row {y} is not 16 characters");
            }
        }
        check(&ITEMS, "items");
        check(&NPCS, "npcs");
        check(&SPELLS, "spells");
        check(&CLASSES, "classes");
        check(&SHOPS, "shops");
        check(&SKILL_MASTERS, "skill_masters");
        check(&DROPS, "drops");
        check(&INNS, "inns");
        check(&TALK, "talk");
        check(&MAPS, "maps");
        check(&QUESTS, "quests");
        check(&GRAPHICS, "graphics");
        check(&DEFAULT, "default");
    }

    #[test]
    fn table_icons_are_distinct_16x16_originals() {
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for table in TABLES {
            let icon = table_icon(table);
            assert_eq!((icon.width(), icon.height()), (16, 16), "{table}");
            assert!(
                icon.rgba().as_chunks::<4>().0.iter().any(|p| p[3] != 0),
                "{table} icon is fully transparent"
            );
            let rgba = icon.rgba().to_vec();
            assert!(!seen.contains(&rgba), "{table} duplicates another icon");
            seen.push(rgba);
        }
        let fallback = table_icon("unknown_table");
        assert_eq!((fallback.width(), fallback.height()), (16, 16));
        assert_eq!(fallback.rgba(), table_icon("").rgba());
    }
}
