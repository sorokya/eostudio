//! Original 16×16 application icon set in the Windows 2000 / classic Office
//! toolbar style.
//!
//! Every icon is a 16-row character grid drawn in code from one shared
//! palette ([`palette`]): dark navy outlines (not pure black), a top-left
//! highlight and bottom-right shadow pixels, and a few fixed accent colours.
//! Nothing is copied from another product. Disabled images are generated from
//! the same art the Win2000 way: the opaque non-white mask is embossed in the
//! button shadow colour with a highlight copy one pixel down and right.

use std::sync::OnceLock;

use bevel::{Image, ImageList};

/// The fixed palette shared by every icon in the set.
pub const fn palette(ch: u8) -> [u8; 4] {
    match ch {
        b'#' => [30, 30, 42, 255],
        b'k' => [56, 56, 68, 255],
        b'W' => [255, 255, 255, 255],
        b'w' => [248, 248, 232, 255],
        b'l' => [216, 216, 208, 255],
        b'g' => [158, 158, 158, 255],
        b'd' => [104, 104, 112, 255],
        b'B' => [42, 92, 168, 255],
        b'b' => [22, 58, 112, 255],
        b'c' => [120, 176, 232, 255],
        b'C' => [200, 224, 248, 255],
        b'R' => [200, 48, 48, 255],
        b'r' => [122, 24, 24, 255],
        b'p' => [240, 144, 128, 255],
        b'G' => [58, 154, 80, 255],
        b'e' => [26, 90, 42, 255],
        b'E' => [144, 216, 144, 255],
        b'Y' => [240, 200, 56, 255],
        b'y' => [168, 120, 24, 255],
        b'L' => [255, 244, 168, 255],
        b'O' => [224, 128, 40, 255],
        b'o' => [248, 176, 96, 255],
        b'N' => [122, 74, 32, 255],
        b'n' => [74, 42, 16, 255],
        b'T' => [216, 176, 120, 255],
        b'A' => [240, 216, 168, 255],
        b'F' => [232, 184, 144, 255],
        b'f' => [184, 128, 80, 255],
        b'P' => [112, 64, 160, 255],
        b'V' => [192, 160, 232, 255],
        _ => [0, 0, 0, 0],
    }
}

/// A named icon in the shared set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Icon {
    New = 0,
    Open = 1,
    Save = 2,
    SaveAll = 3,
    Undo = 4,
    Redo = 5,
    Cut = 6,
    Copy = 7,
    Paste = 8,
    Delete = 9,
    Find = 10,
    Build = 11,
    Options = 12,
    Import = 13,
    Export = 14,
    GitCommit = 15,
    GitPull = 16,
    GitPush = 17,
    GitFetch = 18,
    GitBranch = 19,
    GitSwitch = 20,
    GitHistory = 21,
    GitInit = 22,
    Help = 23,
    About = 24,
    Brush = 25,
    Eraser = 26,
    Fill = 27,
    EyeDropper = 28,
    Select = 29,
    BrushShape = 30,
    Grid = 31,
    Specs = 32,
    Animate = 33,
    Overlays = 34,
    ZoomIn = 35,
    ZoomOut = 36,
    ZoomActual = 37,
    Back = 38,
    Forward = 39,
    Eye = 40,
    EyeHidden = 41,
    Error = 42,
    Warning = 43,
    Info = 44,
    Items = 45,
    Npcs = 46,
    Spells = 47,
    Classes = 48,
    Shops = 49,
    Inns = 50,
    SkillMasters = 51,
    Drops = 52,
    Talk = 53,
    Maps = 54,
    Quests = 55,
    Graphics = 56,
    Strings = 57,
    HelpPages = 58,
    Schemas = 59,
    Formulas = 60,
    Default = 61,
    DropArrow = 62,
}

impl Icon {
    /// Every icon in image-list order.
    pub const ALL: &'static [Icon] = &[
        Icon::New,
        Icon::Open,
        Icon::Save,
        Icon::SaveAll,
        Icon::Undo,
        Icon::Redo,
        Icon::Cut,
        Icon::Copy,
        Icon::Paste,
        Icon::Delete,
        Icon::Find,
        Icon::Build,
        Icon::Options,
        Icon::Import,
        Icon::Export,
        Icon::GitCommit,
        Icon::GitPull,
        Icon::GitPush,
        Icon::GitFetch,
        Icon::GitBranch,
        Icon::GitSwitch,
        Icon::GitHistory,
        Icon::GitInit,
        Icon::Help,
        Icon::About,
        Icon::Brush,
        Icon::Eraser,
        Icon::Fill,
        Icon::EyeDropper,
        Icon::Select,
        Icon::BrushShape,
        Icon::Grid,
        Icon::Specs,
        Icon::Animate,
        Icon::Overlays,
        Icon::ZoomIn,
        Icon::ZoomOut,
        Icon::ZoomActual,
        Icon::Back,
        Icon::Forward,
        Icon::Eye,
        Icon::EyeHidden,
        Icon::Error,
        Icon::Warning,
        Icon::Info,
        Icon::Items,
        Icon::Npcs,
        Icon::Spells,
        Icon::Classes,
        Icon::Shops,
        Icon::Inns,
        Icon::SkillMasters,
        Icon::Drops,
        Icon::Talk,
        Icon::Maps,
        Icon::Quests,
        Icon::Graphics,
        Icon::Strings,
        Icon::HelpPages,
        Icon::Schemas,
        Icon::Formulas,
        Icon::Default,
        Icon::DropArrow,
    ];

    /// The image-list index of this icon.
    pub const fn index(self) -> usize {
        self as usize
    }

    /// A readable display name for tooling, tests and the contact sheet.
    pub const fn name(self) -> &'static str {
        match self {
            Icon::New => "New",
            Icon::Open => "Open",
            Icon::Save => "Save",
            Icon::SaveAll => "Save All",
            Icon::Undo => "Undo",
            Icon::Redo => "Redo",
            Icon::Cut => "Cut",
            Icon::Copy => "Copy",
            Icon::Paste => "Paste",
            Icon::Delete => "Delete",
            Icon::Find => "Find",
            Icon::Build => "Build",
            Icon::Options => "Options",
            Icon::Import => "Import",
            Icon::Export => "Export",
            Icon::GitCommit => "Git Commit",
            Icon::GitPull => "Git Pull",
            Icon::GitPush => "Git Push",
            Icon::GitFetch => "Git Fetch",
            Icon::GitBranch => "Git Branch",
            Icon::GitSwitch => "Git Switch",
            Icon::GitHistory => "Git History",
            Icon::GitInit => "Git Init",
            Icon::Help => "Help",
            Icon::About => "About",
            Icon::Brush => "Brush",
            Icon::Eraser => "Eraser",
            Icon::Fill => "Fill Bucket",
            Icon::EyeDropper => "Eye Dropper",
            Icon::Select => "Select",
            Icon::BrushShape => "Brush Shape",
            Icon::Grid => "Iso Grid",
            Icon::Specs => "Specs",
            Icon::Animate => "Animate",
            Icon::Overlays => "Overlays",
            Icon::ZoomIn => "Zoom In",
            Icon::ZoomOut => "Zoom Out",
            Icon::ZoomActual => "Actual Size",
            Icon::Back => "Back",
            Icon::Forward => "Forward",
            Icon::Eye => "Visible",
            Icon::EyeHidden => "Hidden",
            Icon::Error => "Error",
            Icon::Warning => "Warning",
            Icon::Info => "Info",
            Icon::Items => "Items",
            Icon::Npcs => "NPCs",
            Icon::Spells => "Spells",
            Icon::Classes => "Classes",
            Icon::Shops => "Shops",
            Icon::Inns => "Inns",
            Icon::SkillMasters => "Skill Masters",
            Icon::Drops => "Drops",
            Icon::Talk => "Talk",
            Icon::Maps => "Maps",
            Icon::Quests => "Quests",
            Icon::Graphics => "Graphics",
            Icon::Strings => "Client Strings",
            Icon::HelpPages => "Help Pages",
            Icon::Schemas => "Schemas",
            Icon::Formulas => "Formulas",
            Icon::Default => "Document",
            Icon::DropArrow => "Drop Arrow",
        }
    }

    /// A short snake_case identifier for docs and tests.
    pub const fn id(self) -> &'static str {
        match self {
            Icon::New => "new",
            Icon::Open => "open",
            Icon::Save => "save",
            Icon::SaveAll => "save_all",
            Icon::Undo => "undo",
            Icon::Redo => "redo",
            Icon::Cut => "cut",
            Icon::Copy => "copy",
            Icon::Paste => "paste",
            Icon::Delete => "delete",
            Icon::Find => "find",
            Icon::Build => "build",
            Icon::Options => "options",
            Icon::Import => "import",
            Icon::Export => "export",
            Icon::GitCommit => "git_commit",
            Icon::GitPull => "git_pull",
            Icon::GitPush => "git_push",
            Icon::GitFetch => "git_fetch",
            Icon::GitBranch => "git_branch",
            Icon::GitSwitch => "git_switch",
            Icon::GitHistory => "git_history",
            Icon::GitInit => "git_init",
            Icon::Help => "help",
            Icon::About => "about",
            Icon::Brush => "brush",
            Icon::Eraser => "eraser",
            Icon::Fill => "fill",
            Icon::EyeDropper => "eyedropper",
            Icon::Select => "select",
            Icon::BrushShape => "brush_shape",
            Icon::Grid => "grid",
            Icon::Specs => "specs",
            Icon::Animate => "animate",
            Icon::Overlays => "overlays",
            Icon::ZoomIn => "zoom_in",
            Icon::ZoomOut => "zoom_out",
            Icon::ZoomActual => "zoom_actual",
            Icon::Back => "back",
            Icon::Forward => "forward",
            Icon::Eye => "eye",
            Icon::EyeHidden => "eye_hidden",
            Icon::Error => "error",
            Icon::Warning => "warning",
            Icon::Info => "info",
            Icon::Items => "items",
            Icon::Npcs => "npcs",
            Icon::Spells => "spells",
            Icon::Classes => "classes",
            Icon::Shops => "shops",
            Icon::Inns => "inns",
            Icon::SkillMasters => "skill_masters",
            Icon::Drops => "drops",
            Icon::Talk => "talk",
            Icon::Maps => "maps",
            Icon::Quests => "quests",
            Icon::Graphics => "graphics",
            Icon::Strings => "strings",
            Icon::HelpPages => "help_pages",
            Icon::Schemas => "schemas",
            Icon::Formulas => "formulas",
            Icon::Default => "default",
            Icon::DropArrow => "drop_arrow",
        }
    }
}

const ICON_NEW: [&str; 16] = [
    "................",
    "...#########....",
    "..#WWWWWWWW##...",
    "..#WWWWWWW#wW#..",
    "..#WWWWWWW#WWW#.",
    "..#WWWWWWW####..",
    "..#WWWWWWWWWW#..",
    "..#WWWWWWWWWW#..",
    "..#WWWWWWWWWW#..",
    "..#WWWWWWWWWW#..",
    "..#WWWWWWWWWW#..",
    "..#WWWWWWWWWW#..",
    "..#wwwwwwwwww#..",
    "..############..",
    "................",
    "................",
];

const ICON_OPEN: [&str; 16] = [
    "................",
    "..######........",
    ".#YYYYYY#.......",
    ".#YLLLLY#.......",
    ".#YYYYYY#######.",
    ".#YYYYYYYYYYYY##",
    ".#WLLLLLLLLLL#Y#",
    ".#WWWWWWWWWWW#Y#",
    ".#WWWWWWWWWWW#Y#",
    ".#wwwwwwwwwww#y#",
    ".#wwwwwwwwwww#y#",
    ".#ggggggggggg#y#",
    ".#############y#",
    ".............###",
    "................",
    "................",
];

const ICON_SAVE: [&str; 16] = [
    "................",
    "..############..",
    ".#BBBBBBBBBBBB#.",
    ".#BcccccccccB##.",
    ".#Bc#######cB#W#",
    ".#Bc#WWW###cB#W#",
    ".#Bc#W#####cB#W#",
    ".#Bc#######cB#W#",
    ".#BBBBBBBBBBBB#.",
    ".#BWWWWWWWWWWB#.",
    ".#BWllllllllWB#.",
    ".#BWlgggggggWB#.",
    ".#BWllllllllWB#.",
    ".#BWlgggggggWB#.",
    ".#BBBBBBBBBBBB#.",
    "..############..",
];

const ICON_SAVE_ALL: [&str; 16] = [
    "................",
    "....#########...",
    "...#BBBBBBBBB#..",
    "...#BcccccccB#..",
    "...#Bc#####cB#..",
    "...#Bc#WWW#cB#..",
    "...#Bc#####cB#..",
    ".####BBBBBBB#...",
    ".#BBBBBBBBBB###.",
    ".#BcccccccB#WW#.",
    ".#Bc#####cB###..",
    ".#Bc#WWW#cB#....",
    ".#Bc#####cB#....",
    ".#BBBBBBBBB#....",
    "..##########....",
    "................",
];

const ICON_UNDO: [&str; 16] = [
    "................",
    "................",
    ".......####.....",
    "......#BBBB#....",
    ".....#BBccBB#...",
    "....#BBcc#BB#...",
    "...#BBcc#.#BB#..",
    "..#BBcc#...#BB#.",
    "..#BBc#....#BB#.",
    "..#BBB#....###..",
    "..#BBBB####.....",
    "...#BBBBBBB##...",
    "....#BBBBBBB#...",
    ".....########...",
    "................",
    "................",
];

const ICON_REDO: [&str; 16] = [
    "................",
    "................",
    ".....####.......",
    "....#BBBB#......",
    "...#BBccBB#.....",
    "...#BB#ccBB#....",
    "..#BB#.#ccBB#...",
    ".#BB#...#ccBB#..",
    ".#BB#....#cBB#..",
    "..###....#BBB#..",
    ".....####BBBB#..",
    "...##BBBBBBB#...",
    "...#BBBBBBB#....",
    "...########.....",
    "................",
    "................",
];

const ICON_CUT: [&str; 16] = [
    "................",
    "....##....##....",
    "...#gg#..#gg#...",
    "....#gg##gg#....",
    ".....#gggg#.....",
    "......#gg#......",
    ".....#g##g#.....",
    "....#g#..#g#....",
    "...#RR#..#RR#...",
    "..#RRR#..#RRR#..",
    "..#RrR#..#RrR#..",
    "...#RR#..#RR#...",
    "....##....##....",
    "................",
    "................",
    "................",
];

const ICON_COPY: [&str; 16] = [
    "................",
    "....#########...",
    "...#WWWWWWWW#...",
    "...#WggggggW#...",
    "...#WWWWWWWW#...",
    "..#WWwWWWWW#....",
    "..#WWwWWWWW###..",
    "..#WgggggggWW#..",
    "..#WWWWWWWWWW#..",
    "..#WWwwwwwwWW#..",
    "..#WWWWWWWWWW#..",
    "..#WWwwwwwwWW#..",
    "..############..",
    "................",
    "................",
    "................",
];

const ICON_PASTE: [&str; 16] = [
    "................",
    "....#######.....",
    "...#gggggg#.....",
    "..#TTTTTTTT#....",
    "..#TTTTTTTT#....",
    "..#TWWWWWWT#....",
    "..#TWllllWT#....",
    "..#TWlgglWT#....",
    "..#TWllllWT#....",
    "..#TWlgglWT#....",
    "..#TWllllWT#....",
    "..#TWWWWWWT#....",
    "..#TTTTTTTT#....",
    "..##########....",
    "................",
    "................",
];

const ICON_DELETE: [&str; 16] = [
    "................",
    "...####....####.",
    "..#RRRR#..#RRRR#",
    "..#RppR#..#RppR#",
    "...#RR#....#RR#.",
    "....##......##..",
    ".....#######....",
    "....#RRRRRRR#...",
    "...#RRpppppRR#..",
    "...#RRRpppRRR#..",
    "....#RRRRRRR#...",
    "....#RrrrrrR#...",
    ".....#RRRRR#....",
    "......#####.....",
    "................",
    "................",
];

const ICON_FIND: [&str; 16] = [
    "................",
    "..####....####..",
    ".#BBBB#..#BBBB#.",
    "#BccccB##BccccB#",
    "#Bc##cB##Bc##cB#",
    "#BcW#cB##BcW#cB#",
    "#Bc###B##Bc###B#",
    "#BccccB##BccccB#",
    ".#BBBB#..#BBBB#.",
    "..#BB#....#BB#..",
    ".#BB#......#BB#.",
    "#BB#........#BB#",
    "###..........###",
    "................",
    "................",
    "................",
];

const ICON_BUILD: [&str; 16] = [
    "................",
    ".......#####....",
    "......#ggggg#...",
    ".....#gdddddg#..",
    ".....#gdddddg#..",
    "......#ggggg#...",
    ".......#NN#.....",
    "......#NN#......",
    ".....#NN#.......",
    "....#NN#........",
    "...#NN#.........",
    "..#NN#..........",
    ".#NN#...........",
    "###.............",
    "................",
    "................",
];

const ICON_OPTIONS: [&str; 16] = [
    "................",
    "......####......",
    ".....#gggg#.....",
    "..#..#g##g#..#..",
    ".#gg##gggg##gg#.",
    ".#ggggg##ggggg#.",
    "..##ggg##ggg##..",
    "...##gggggg##...",
    "...#gg####gg#...",
    "...#gg#..#gg#...",
    "...#gggggggg#...",
    "....#gggggg#....",
    ".....#gggg#.....",
    "......####......",
    "................",
    "................",
];

const ICON_IMPORT: [&str; 16] = [
    "................",
    ".######.........",
    "#YYYYYY#........",
    "#YLLLLY#........",
    "#YYYYYY#########",
    "#YYYYYYYYYYYYYY#",
    "#YYYYYYYY###GGG#",
    "#YYYYYYY#GGGGG##",
    "#YYYYYYY#GGEGG#.",
    "#YYYYYYY#GGGGG#.",
    "#YYYYYYY#######.",
    "#YYYYYYY#.......",
    "#wwwwwww#.......",
    "#########.......",
    "................",
    "................",
];

const ICON_EXPORT: [&str; 16] = [
    "................",
    ".######.........",
    "#YYYYYY#........",
    "#YLLLLY#........",
    "#YYYYYY#########",
    "#YYYYYYYYYYYYYY#",
    "#YYYYYYY###GGGG#",
    "#YYYYYYY#GGGGGG#",
    "#YYYYYYY#GGEGG##",
    "#YYYYYYY#GGGGG#.",
    "#YYYYYYY#######.",
    "#YYYYYYY#.......",
    "#wwwwwww#.......",
    "#########.......",
    "................",
    "................",
];

const ICON_GIT_COMMIT: [&str; 16] = [
    "................",
    ".......##.......",
    "......#BB#......",
    ".....#BccB#.....",
    ".....#BccB#.....",
    "......#BB#......",
    ".......##.......",
    "..#....##....#..",
    ".#B##########B#.",
    ".#B##########B#.",
    "..#....##....#..",
    ".......##.......",
    "......#BB#......",
    ".....#BccB#.....",
    ".....#BccB#.....",
    "......####......",
];

const ICON_GIT_PULL: [&str; 16] = [
    "................",
    "......####......",
    ".....#gBBg#.....",
    "....#gBccBg#....",
    "....#gBccBg#....",
    ".....#gBBg#.....",
    "......#BB#......",
    "...#..#BB#..#...",
    "..#G#.#BB#.#G#..",
    "..#GG##BB##GG#..",
    "...#GGGBBGGG#...",
    "....#GGGGGG#....",
    ".....#GGGG#.....",
    "......####......",
    "................",
    "................",
];

const ICON_GIT_PUSH: [&str; 16] = [
    "................",
    "......####......",
    ".....#GGGG#.....",
    "....#GGGGGG#....",
    "...#GGGBBGGG#...",
    "..#GG##BB##GG#..",
    "..#G#.#BB#.#G#..",
    "...#..#BB#..#...",
    "......#BB#......",
    ".....#gBBg#.....",
    "....#gBccBg#....",
    "....#gBccBg#....",
    ".....#gBBg#.....",
    "......####......",
    "................",
    "................",
];

const ICON_GIT_FETCH: [&str; 16] = [
    "................",
    ".....######.....",
    "..###BBBBBB###..",
    ".#BBB#cccc#BBB#.",
    "#BB#B#BBBB#B#BB#",
    "#BB#B#BBBB#B#BB#",
    ".#BB##BBBB##BB#.",
    "..#BBB#BB#BBB#..",
    "....#BB##BB#....",
    ".....#G##G#.....",
    "....##G##G##....",
    "...#GG#GG#GG#...",
    "...#G##GG##G#...",
    "....#GGGGGG#....",
    ".....#GGGG#.....",
    "......####......",
];

const ICON_GIT_BRANCH: [&str; 16] = [
    "................",
    "..###...........",
    ".#BBB#..........",
    ".#BccB#.........",
    "..#BB#..........",
    "...#B#..........",
    "...#B#....###...",
    "...#B#...#G#....",
    "...#B###.#G#....",
    "...#BBBB##G#....",
    "....#BBBG#G#....",
    ".....#BB#G#.....",
    "......#GGG#.....",
    ".......###......",
    "................",
    "................",
];

const ICON_GIT_SWITCH: [&str; 16] = [
    "................",
    "..###...........",
    ".#BBB#..........",
    ".#BccB#.........",
    "..#BB#....###...",
    "...#B#...#G##...",
    "...#B#....#G##..",
    "...#B###...#G#..",
    "...#BBBB####G#..",
    "....#BBGGGGG#...",
    ".....#GB#.......",
    "....#G#B#.......",
    "...#G#.#B#......",
    "...#G#..#B#.....",
    "..#G#...#B#.....",
    "..###....##.....",
];

const ICON_GIT_HISTORY: [&str; 16] = [
    "................",
    ".....#######....",
    "....#BBBBBBB#...",
    "...#BB#####BB#..",
    "..#BB#WWWWW#BB#.",
    "..#B#WW#WWWW#B#.",
    "..#B#WW#WWWW#B#.",
    "..#B#WW###WW#B#.",
    "..#B#WWWWWWW#B#.",
    "..#BB#WWWWW#BB#.",
    "...#BB#####BB#..",
    "....#BBBBBBB#...",
    ".....#######....",
    "................",
    "................",
    "................",
];

const ICON_GIT_INIT: [&str; 16] = [
    "................",
    "....######......",
    "...#BBBBBB#.....",
    "..#BccccccB#....",
    "..#Bc###ccB#....",
    "..#Bc#G#ccB#....",
    "..#Bc###ccB#....",
    "..#BccccccB#....",
    "..#BccccccB#....",
    "..#Bc####cB#....",
    "..#BccccccB#....",
    "..#BccccccB#....",
    "...#BBBBBB#.....",
    "....######......",
    "................",
    "................",
];

const ICON_HELP: [&str; 16] = [
    "................",
    "....#######.....",
    "...#BBBBBBB#....",
    "..#BBccccccc#...",
    "..#BBcc###cc#...",
    "..#BBc#WW#c#....",
    "..#BBc#WW#c#....",
    "..#BBcc##cc#....",
    "..#BBcccWc#.....",
    "..#BBccc##c#....",
    "..#BBcccWc#.....",
    "..#BBccccc#.....",
    "...#BBc###c#....",
    "....#BBBBBB#....",
    ".....######.....",
    "................",
];

const ICON_ABOUT: [&str; 16] = [
    "................",
    "....#######.....",
    "...#WWWWWWW#....",
    "..#WW#####WW#...",
    "..#WWW###WWW#...",
    "..#WWW###WWW#...",
    "..#WWWWWWWWW#...",
    "..#WWW###WWW#...",
    "..#WWW###WWW#...",
    "..#WWW###WWW#...",
    "..#WWW###WWW#...",
    "..#WWW###WWW#...",
    "..#WW#####WW#...",
    "...#WWWWWWW#....",
    "....#######.....",
    "................",
];

const ICON_BRUSH: [&str; 16] = [
    "................",
    "...........####.",
    "..........#LLL##",
    ".........#YYY#L#",
    "........#YYY#y#.",
    ".......#YYY#y#..",
    "......#YYY#y#...",
    ".....#YYY#y#....",
    "....#YYY#y#.....",
    "...#YYY#y#......",
    "..#OOO#y#.......",
    "..#Ooo##........",
    ".#Ooo#..........",
    ".#O#p#..........",
    "..##p#..........",
    "....#...........",
];

const ICON_ERASER: [&str; 16] = [
    "................",
    "................",
    ".........####...",
    "........#ppp##..",
    ".......#pWW#pp#.",
    "......#pWWW#pp#.",
    ".....#pWWW#pp#..",
    "....#pWWW#pp#...",
    "...#pWWW#pp#....",
    "..#pWWW#pp#.....",
    "..#WWWW#pp#.....",
    "..#WWW#pp#......",
    "..#WW#pp#.......",
    "...##pp#........",
    "....####........",
    "................",
];

const ICON_FILL: [&str; 16] = [
    "................",
    ".......##.......",
    "......#BB#......",
    ".....#BccB#.....",
    "....#BccccB#....",
    "...#Bc####cB#...",
    "..#Bc#WWWW#cB#..",
    "..#Bc#WllW#cB#..",
    ".#Bc#WWWWWW#B#..",
    ".#Bc#WllllW#B#..",
    ".#Bc#WWWWWW#B#..",
    "..#Bc#WlllW#B#..",
    "...#Bc####cB#...",
    "....#BBBBBB#....",
    ".....#O##O#.....",
    "......OO#O......",
];

const ICON_EYEDROPPER: [&str; 16] = [
    "................",
    "..........####..",
    ".........#ppp##.",
    "........#pWWpp#.",
    ".......#pWpp##..",
    "......#pWpp#....",
    ".....#pppp#.....",
    "....#gggg#......",
    "...#gWWgg#......",
    "..#gWWgg#.......",
    ".#gWWgg#........",
    ".#gWgg#.........",
    ".#ggg#..........",
    "..#g#...........",
    "..#p#...........",
    "...#............",
];

const ICON_SELECT: [&str; 16] = [
    "................",
    "................",
    "..##.##.##.##...",
    "..#.........#...",
    "..#.........#...",
    "................",
    "..#.........#...",
    "..#.........#...",
    "................",
    "..#.........#...",
    "..#.........#...",
    "................",
    "..#.........#...",
    "..#.........#...",
    "..##.##.##.##...",
    "................",
];

const ICON_BRUSH_SHAPE: [&str; 16] = [
    "................",
    "................",
    "..############..",
    "..#WW##WW##WW#..",
    "..#Wl##Wl##Wl#..",
    "..#ll##ll##ll#..",
    "..############..",
    "..#WW##BB##WW#..",
    "..#Wl##Bc##Wl#..",
    "..#ll##cc##ll#..",
    "..############..",
    "..#WW##WW##WW#..",
    "..#Wl##Wl##Wl#..",
    "..#ll##ll##ll#..",
    "..############..",
    "................",
];

const ICON_GRID: [&str; 16] = [
    "................",
    ".......##.......",
    "......#CC#......",
    ".....#CggC#.....",
    "....#Cg##gC#....",
    "...#Cg#gg#gC#...",
    "..#Cg#gggg#gC#..",
    ".#Cg#gg##gg#gC#.",
    ".#Cg#gg##gg#gC#.",
    "..#Cg#gggg#gC#..",
    "...#Cg#gg#gC#...",
    "....#Cg##gC#....",
    ".....#CggC#.....",
    "......#CC#......",
    ".......##.......",
    "................",
];

const ICON_SPECS: [&str; 16] = [
    "................",
    ".......##.......",
    "......#BB#......",
    ".....#BccB#.....",
    "....#Bc##cB#....",
    "...#Bc#YY#cB#...",
    "..#Bc#YLLY#cB#..",
    ".#Bc#YYLLYY#cB#.",
    ".#Bc#YYLLYY#cB#.",
    "..#Bc#YLLY#cB#..",
    "...#Bc#YY#cB#...",
    "....#Bc##cB#....",
    ".....#BccB#.....",
    "......#BB#......",
    ".......##.......",
    "................",
];

const ICON_ANIMATE: [&str; 16] = [
    "................",
    "..############..",
    "..#WW##WW##WW#..",
    "..#WWWWWWWWWW#..",
    "..#WWBBBBWWWW#..",
    "..#WWBBBBBBWW#..",
    "..#WWBBBBBBBB#..",
    "..#WWBBBBBBBB#..",
    "..#WWBBBBBBWW#..",
    "..#WWBBBBWWWW#..",
    "..#WWWWWWWWWW#..",
    "..#WW##WW##WW#..",
    "..#gggggggggg#..",
    "..############..",
    "................",
    "................",
];

const ICON_OVERLAYS: [&str; 16] = [
    "................",
    "....########....",
    "...#WWWWWWWW#...",
    "..#WWWWWWWWWW#..",
    "..#WWllllllWW#..",
    "..#WWWWWWWWWW#..",
    "...#WWWWWWWW#...",
    "..##########....",
    "..#cccccccc###..",
    ".#cccccccccc#W#.",
    ".#cc########WW#.",
    ".#cc#WWWWWWWW#..",
    ".#cc#WWWWWWWW#..",
    ".###WWWWWWWW#...",
    "....########....",
    "................",
];

const ICON_ZOOM_IN: [&str; 16] = [
    "................",
    "....#####.......",
    "...#CCCCC#......",
    "..#CC###CC#.....",
    "..#CC#W#CC#.....",
    "..#CC#W#CC#.....",
    "..#CC###CC#.....",
    "..#CCCCCCC#.....",
    "...#CCCCC#......",
    "....####BB#.....",
    "........#BB#....",
    ".........#BB#...",
    "..........#BB#..",
    "...........#BB#.",
    "............###.",
    "................",
];

const ICON_ZOOM_OUT: [&str; 16] = [
    "................",
    "....#####.......",
    "...#CCCCC#......",
    "..#CCCCCCC#.....",
    "..#CC###CC#.....",
    "..#CCCCCCC#.....",
    "..#CCCCCCC#.....",
    "..#CCCCCCC#.....",
    "...#CCCCC#......",
    "....####BB#.....",
    "........#BB#....",
    ".........#BB#...",
    "..........#BB#..",
    "...........#BB#.",
    "............###.",
    "................",
];

const ICON_ZOOM_ACTUAL: [&str; 16] = [
    "................",
    "....#####.......",
    "...#CCCCC#......",
    "..#CCCCCCC#.....",
    "..#CC#W#CC#.....",
    "..#CC#W#CC#.....",
    "..#CCC#CCC#.....",
    "..#CC#W#CC#.....",
    "...#CCCCC#......",
    "....####BB#.....",
    "........#BB#....",
    ".........#BB#...",
    "..........#BB#..",
    "...........#BB#.",
    "............###.",
    "................",
];

const ICON_BACK: [&str; 16] = [
    "................",
    "................",
    "........###.....",
    ".......#GG#.....",
    "......#GEG#.....",
    ".....#GEEG#.....",
    "....#GEEEG#.....",
    "...#GEEEEEG#....",
    "..#GEEEEEEEG#...",
    "...#GEEEEEG#....",
    "....#GEEEG#.....",
    ".....#GEG#......",
    "......#GG#......",
    ".......###......",
    "................",
    "................",
];

const ICON_FORWARD: [&str; 16] = [
    "................",
    "................",
    "....###.........",
    "....#GG#........",
    "....#GEG#.......",
    "....#GEEG#......",
    "....#GEEEG#.....",
    "...#GEEEEEG#....",
    "..#GEEEEEEEG#...",
    "...#GEEEEEG#....",
    "....#GEEEG#.....",
    ".....#GEG#......",
    ".....#GG#.......",
    ".....##.........",
    "................",
    "................",
];

const ICON_EYE: [&str; 16] = [
    "................",
    "................",
    "................",
    "....######......",
    "..#WW######W#...",
    ".#WW#BB##BB#W#..",
    "#WW#BBccBBcc#W#.",
    "#WW#BBc##cBB#W#.",
    "#WW#BBc##cBB#W#.",
    "#WW#BBccBBcc#W#.",
    ".#WW#BB##BB#W#..",
    "..#WW######W#...",
    "....######......",
    "................",
    "................",
    "................",
];

const ICON_EYE_HIDDEN: [&str; 16] = [
    "................",
    "................",
    "................",
    ".....#######....",
    "...#WW#####WW#..",
    "..#WW#BBBB#WW#..",
    ".#WW#BB#BBB#WW#.",
    ".#W#BB#BB#BB#W#.",
    ".#W#BB#BB#BB#W#.",
    "..#WW#BBBB#WW#..",
    "...#WW#####WW#..",
    "....#######.....",
    "..##WWWWWWWW##..",
    ".#gg########gg#.",
    "..#gggggggggg#..",
    "................",
];

const ICON_ERROR: [&str; 16] = [
    "................",
    ".....######.....",
    "...##RRRRRR##...",
    "..#RRpprrrrRR#..",
    ".#RRpp####rrRR#.",
    ".#Rpp##WW##rrR#.",
    "#Rp##WW##WW##rR#",
    "#Rp#WW####WW#rR#",
    "#Rp#WW####WW#rR#",
    "#Rp##WW##WW##rR#",
    ".#Rrr##WW##rrR#.",
    ".#RRrr####rrRR#.",
    "..#RRrrrrrrRR#..",
    "...##RRRRRR##...",
    ".....######.....",
    "................",
];

const ICON_WARNING: [&str; 16] = [
    "................",
    ".......##.......",
    "......#YY#......",
    ".....#YLLY#.....",
    "....#YLYYLY#....",
    "....#YY##YY#....",
    "...#YYY##YYY#...",
    "...#YYY##YYY#...",
    "..#YYYY##YYYY#..",
    "..#YYYY##YYYY#..",
    "..#YYYYYYYYYY#..",
    ".#YYYYY##YYYYY#.",
    ".#YYYYY##YYYYY#.",
    ".#YyyyyyyyyyyY#.",
    "..#yyyyyyyyyy#..",
    "...##########...",
];

const ICON_INFO: [&str; 16] = [
    "................",
    ".....######.....",
    "...#BBBBBBBB#...",
    "..#BBccccccBB#..",
    "..#BBccWWccBB#..",
    "..#BBccccccBB#..",
    "..#BBccWWccBB#..",
    "..#BBccWWccBB#..",
    "..#BBccWWccBB#..",
    "..#BBccWWccBB#..",
    "..#BBccWWccBB#..",
    "..#BBccccccBB#..",
    "..#BBccccccBB#..",
    "...#BBBBBBBB#...",
    ".....######.....",
    "................",
];

const ICON_ITEMS: [&str; 16] = [
    "................",
    "..........####..",
    ".........#CCCC#.",
    "........#CCcc#..",
    ".......#CCcc#...",
    "......#CCcc#....",
    ".....#CCcc#.....",
    "....#CCcc#......",
    "...#CCcc#.......",
    "..#LLcc#........",
    "..#YLL#.........",
    ".#YYY#..........",
    ".#YY#...........",
    "..##............",
    "................",
    "................",
];

const ICON_NPCS: [&str; 16] = [
    "................",
    ".....######.....",
    "....#FFFFFF#....",
    "...#FFwwwwFF#...",
    "...#FFw##wFF#...",
    "...#FFw##wFF#...",
    "...#FFFFFFFF#...",
    "....#FFffFF#....",
    ".....##ff##.....",
    "....##BBBB##....",
    "...#BBccccBB#...",
    "..#BBcBBBBcBB#..",
    "..#BBcBBBBcBB#..",
    "..#BB#BBBB#BB#..",
    "...#B#....#B#...",
    "....#......#....",
];

const ICON_SPELLS: [&str; 16] = [
    "................",
    ".......##.......",
    "......#LL#......",
    ".....#LYYL#.....",
    "..##..#YY#..##..",
    ".#LL#.#YY#.#LL#.",
    "..#LL#YYYY#LL#..",
    "...#LYYYYYYL#...",
    "...#LYYYYYYL#...",
    "..#LL#YYYY#LL#..",
    ".#LL#.#YY#.#LL#.",
    "..##..#YY#..##..",
    ".....#LYYL#.....",
    "......#LL#......",
    ".......##.......",
    "................",
];

const ICON_CLASSES: [&str; 16] = [
    "................",
    "....########....",
    "...#BBBBBBBB#...",
    "..#BBccccccBB#..",
    "..#BBc####cBB#..",
    "..#BBc#LL#cBB#..",
    "..#BBc#LL#cBB#..",
    "..#BBc#YY#cBB#..",
    "..#BBc#YY#cBB#..",
    "..#BBc#YY#cBB#..",
    "...#BB#YY#BB#...",
    "...#BB#YY#BB#...",
    "....##YYYY##....",
    ".....######.....",
    "................",
    "................",
];

const ICON_SHOPS: [&str; 16] = [
    "................",
    "....#######.....",
    "...#RRRRRRR#....",
    "..#RRWWRRWWRR#..",
    ".#RRRWWRRWWRRR#.",
    ".#RRRRRRRRRRRR#.",
    "#RRRRRRRRRRRRRR#",
    ".#TTTTTTTTTTTT#.",
    ".#TWWWWWWWWWWT#.",
    ".#TWllllllllWT#.",
    ".#TWlgggggglWT#.",
    ".#TWllllllllWT#.",
    ".#TWlgggggglWT#.",
    "..#TWWWWWWWWT#..",
    "...##########...",
    "................",
];

const ICON_INNS: [&str; 16] = [
    "................",
    ".......##.......",
    "......#RR#......",
    ".....#RRRR#.....",
    "....#RRppRR#....",
    "...#RRRRRRRR#...",
    "..#RRRRRRRRRR#..",
    ".#RRRRRRRRRRRR#.",
    ".#WWWWWWWWWWWW#.",
    ".#WllllllllllW#.",
    ".#Wl##llll##lW#.",
    ".#Wl##llll##lW#.",
    ".#Wl##llll##lW#.",
    ".#WllllllllllW#.",
    "..############..",
    "................",
];

const ICON_SKILL_MASTERS: [&str; 16] = [
    "................",
    "....########....",
    "...#YYYYYYYY#...",
    "..#YYLLLLLLYY#..",
    "..#YYL####LYY#..",
    "..#YYL#BB#LYY#..",
    "..#YYL#BB#LYY#..",
    "..#YYL####LYY#..",
    "..#YYLLLLLLYY#..",
    "..#YYYYYYYYYY#..",
    "...#YYYYYYYY#...",
    "....##YYYY##....",
    ".....#RRRR#.....",
    "....#RRRRRR#....",
    ".....##RR##.....",
    ".......##.......",
];

const ICON_DROPS: [&str; 16] = [
    "................",
    ".......##.......",
    "......#OO#......",
    ".....#OooO#.....",
    "....#OOooOO#....",
    "...#OOoOOoOO#...",
    "...#OoOOOOoO#...",
    "...#OOOOOOOO#...",
    "....#OOOOOO#....",
    "....##OOOO##....",
    "...#WWWWWWWW#...",
    "..#WllllllllW#..",
    "..#Wlg#ggggggW#.",
    "..#WlllllllllW#.",
    "..############..",
    "................",
];

const ICON_TALK: [&str; 16] = [
    "................",
    "...########.....",
    "..#WWWWWWWW#....",
    ".#WWWWWWWWWW#...",
    ".#WW######WW#...",
    ".#WWWWWWWWWW#...",
    ".#WW######WW#...",
    ".#WWWWWWWWWW#...",
    ".#WW####WWW#....",
    ".#WWWWWWWWW#....",
    "..#WWWWWWW#.....",
    "...#WWWW#WWW#...",
    "....#WW##WWW#...",
    ".....##..#WW#...",
    "..........##....",
    "................",
];

const ICON_MAPS: [&str; 16] = [
    "................",
    "...###########..",
    "..#GGGG#GGGGG#..",
    "..#GGGG#GGGGGg#.",
    "..#GGBG#GGGGGg#.",
    "..#GGGB#GGGGGg#.",
    "..#GGGB#GGGGGg#.",
    "..#GGGG#BGGGGg#.",
    "..#GGGG#GBGGGg#.",
    "..#GGGG#GGBGGg#.",
    "..#GGGG#GGGBGg#.",
    "..#GGGG#GGGGGg#.",
    "..#gggg#gggggg#.",
    "...###########..",
    "................",
    "................",
];

const ICON_QUESTS: [&str; 16] = [
    "................",
    "....########....",
    "...#WWWWWWWW#...",
    "..#WW####WWWW#..",
    "..#WW#YY#WWWW#..",
    "..#WW#YY#WWWW#..",
    "..#WW####WWWW#..",
    "..#WWWW#WWWWW#..",
    "..#WWWW#WWWWW#..",
    "..#WWWWWWWWWW#..",
    "..#WW####WWWW#..",
    "..#WW#WW#WWWW#..",
    "..#WW####WWWW#..",
    "..#wwwwwwwwww#..",
    "...#gggggggg#...",
    "....########....",
];

const ICON_GRAPHICS: [&str; 16] = [
    "................",
    "..############..",
    "..#BBBBBBBBBB#..",
    "..#BCCBBBBBBB#..",
    "..#BCYYBBBBBB#..",
    "..#BBYYBBBBBB#..",
    "..#BBBBBBBBBB#..",
    "..#BBBBBGGGBB#..",
    "..#BBBBGGEGGB#..",
    "..#BBBGGEGGGB#..",
    "..#BBGGEGGGGB#..",
    "..#BGGGGGGGgg#..",
    "..#gggggggggg#..",
    "..############..",
    "................",
    "................",
];

const ICON_STRINGS: [&str; 16] = [
    "................",
    "..############..",
    "..#WWWWWWWWWW#..",
    "..#WW##WW##WW#..",
    "..#WWWWWWWWWW#..",
    "..#WW##WW##WW#..",
    "..#WWWWWWWWWW#..",
    "..#WW##WW##WW#..",
    "..#WWWWWWWWWW#..",
    "..#WW##WW##WW#..",
    "..#WWWWWWWWWW#..",
    "..#wwwwwwwwww#..",
    "..#llllllllll#..",
    "..############..",
    "................",
    "................",
];

const ICON_HELP_PAGES: [&str; 16] = [
    "................",
    "....########....",
    "...#WWWWWWWW#...",
    "..#WWWWWWWWWW#..",
    "..#WWW####WWW#..",
    "..#WW#BBBB#WW#..",
    "..#WW#BB##B#WW#.",
    "..#WWW###BB#WW#.",
    "..#WWWWW#BB#WW#.",
    "..#WWWWW#BB#WW#.",
    "..#WWWWW####WW#.",
    "..#WWWWW#BB#WW#.",
    "..#WWWWW####WW#.",
    "..#wwwwwwwwww#..",
    "...gggggggggg...",
    "....########....",
];

const ICON_SCHEMAS: [&str; 16] = [
    "................",
    "....########....",
    "...#CCCCCCCC#...",
    "..#CCCCCCCCCC#..",
    "..#C#######CC#..",
    "..#C#BBBBB#CC#..",
    "..#C#######CC#..",
    "..#CCCCCCCCCC#..",
    "..#CC##CC##CC#..",
    "..#CC##CC##CC#..",
    "..#CC##CC##CC#..",
    "..#CC##CC##CC#..",
    "..#CCCCCCCCCC#..",
    "..#wwwwwwwwww#..",
    "...#gggggggg#...",
    "....########....",
];

const ICON_FORMULAS: [&str; 16] = [
    "................",
    "....########....",
    "...#WWWWWWWW#...",
    "..#WWWWWWWWWW#..",
    "..#WWB#####WW#..",
    "..#WWWBBWWBWW#..",
    "..#WWWWBBWWWW#..",
    "..#WWWWWBBWWW#..",
    "..#WWWWBBWWWW#..",
    "..#WWWBWWBBWW#..",
    "..#WWB#####WW#..",
    "..#wwwwwwwwww#..",
    "..#llllllllll#..",
    "...#gggggggg#...",
    "....########....",
    "................",
];

const ICON_DEFAULT: [&str; 16] = [
    "................",
    "....########....",
    "...#WWWWWWWW#...",
    "..#WWWWWWWWWW#..",
    "..#WWllllllWW#..",
    "..#WWllllllWW#..",
    "..#WWWWWWWWWW#..",
    "..#WWllllllWW#..",
    "..#WWllllllWW#..",
    "..#WWWWWWWWWW#..",
    "..#WWllllllWW#..",
    "..#WWllllllWW#..",
    "..#WWWWWWWWWW#..",
    "..#wwwwwwwwww#..",
    "...#gggggggg#...",
    "....########....",
];

const ICON_DROP_ARROW: [&str; 16] = [
    "................",
    "................",
    "................",
    "................",
    "....########....",
    "....#WWWWWW#....",
    ".....#gggg#.....",
    "......#gg#......",
    ".......##.......",
    "................",
    "................",
    "................",
    "................",
    "................",
    "................",
    "................",
];

/// The character grids in [`Icon`] order.
const ART: [&[&str; 16]; 63] = [
    &ICON_NEW,
    &ICON_OPEN,
    &ICON_SAVE,
    &ICON_SAVE_ALL,
    &ICON_UNDO,
    &ICON_REDO,
    &ICON_CUT,
    &ICON_COPY,
    &ICON_PASTE,
    &ICON_DELETE,
    &ICON_FIND,
    &ICON_BUILD,
    &ICON_OPTIONS,
    &ICON_IMPORT,
    &ICON_EXPORT,
    &ICON_GIT_COMMIT,
    &ICON_GIT_PULL,
    &ICON_GIT_PUSH,
    &ICON_GIT_FETCH,
    &ICON_GIT_BRANCH,
    &ICON_GIT_SWITCH,
    &ICON_GIT_HISTORY,
    &ICON_GIT_INIT,
    &ICON_HELP,
    &ICON_ABOUT,
    &ICON_BRUSH,
    &ICON_ERASER,
    &ICON_FILL,
    &ICON_EYEDROPPER,
    &ICON_SELECT,
    &ICON_BRUSH_SHAPE,
    &ICON_GRID,
    &ICON_SPECS,
    &ICON_ANIMATE,
    &ICON_OVERLAYS,
    &ICON_ZOOM_IN,
    &ICON_ZOOM_OUT,
    &ICON_ZOOM_ACTUAL,
    &ICON_BACK,
    &ICON_FORWARD,
    &ICON_EYE,
    &ICON_EYE_HIDDEN,
    &ICON_ERROR,
    &ICON_WARNING,
    &ICON_INFO,
    &ICON_ITEMS,
    &ICON_NPCS,
    &ICON_SPELLS,
    &ICON_CLASSES,
    &ICON_SHOPS,
    &ICON_INNS,
    &ICON_SKILL_MASTERS,
    &ICON_DROPS,
    &ICON_TALK,
    &ICON_MAPS,
    &ICON_QUESTS,
    &ICON_GRAPHICS,
    &ICON_STRINGS,
    &ICON_HELP_PAGES,
    &ICON_SCHEMAS,
    &ICON_FORMULAS,
    &ICON_DEFAULT,
    &ICON_DROP_ARROW,
];

fn render(icon: Icon) -> Image {
    let rows = ART[icon.index()];
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for row in rows {
        debug_assert_eq!(row.len(), 16);
        for ch in row.bytes() {
            rgba.extend_from_slice(&palette(ch));
        }
    }
    Image::from_rgba(16, 16, rgba).expect("static 16×16 icon grid is valid")
}

fn render_disabled(icon: Icon) -> Image {
    let rows = ART[icon.index()];
    let mut mask = [[false; 16]; 16];
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.bytes().enumerate() {
            let pixel = palette(ch);
            // The Win2000 disabled mask keeps every opaque pixel that is not pure white.
            if pixel[3] >= 0x80 && pixel[..3] != [0xff, 0xff, 0xff] {
                mask[y][x] = true;
            }
        }
    }
    let mut pixels = vec![[0u8; 4]; 16 * 16];
    let highlight = [0xff, 0xff, 0xff, 0xff];
    let shadow = [0x80, 0x80, 0x80, 0xff];
    // bevel paints the highlight copy first, then the shadow on top.
    for y in 0..16 {
        for x in 0..16 {
            if mask[y][x] && y + 1 < 16 && x + 1 < 16 {
                pixels[(y + 1) * 16 + (x + 1)] = highlight;
            }
        }
    }
    for y in 0..16 {
        for x in 0..16 {
            if mask[y][x] {
                pixels[y * 16 + x] = shadow;
            }
        }
    }
    let rgba = pixels.into_iter().flatten().collect();
    Image::from_rgba(16, 16, rgba).expect("static 16×16 disabled icon grid is valid")
}

static IMAGES: OnceLock<Vec<Image>> = OnceLock::new();
static DISABLED_IMAGES: OnceLock<Vec<Image>> = OnceLock::new();

/// The 16×16 image for `icon`.
pub fn image(icon: Icon) -> Image {
    let images = IMAGES.get_or_init(|| Icon::ALL.iter().copied().map(render).collect());
    images[icon.index()].clone()
}

/// The disabled, embossed-grey variant for `icon`.
pub fn disabled_image(icon: Icon) -> Image {
    let images =
        DISABLED_IMAGES.get_or_init(|| Icon::ALL.iter().copied().map(render_disabled).collect());
    images[icon.index()].clone()
}

/// An `ImageList` holding every icon in [`Icon::ALL`] order, ready for toolbars,
/// menus, trees and lists.
pub fn image_list() -> ImageList {
    let mut list = ImageList::new(16, 16);
    for &icon in Icon::ALL {
        list.add(&image(icon));
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known_char(ch: u8) -> bool {
        matches!(
            ch,
            b'.' | b'#'
                | b'k'
                | b'W'
                | b'w'
                | b'l'
                | b'g'
                | b'd'
                | b'B'
                | b'b'
                | b'c'
                | b'C'
                | b'R'
                | b'r'
                | b'p'
                | b'G'
                | b'e'
                | b'E'
                | b'Y'
                | b'y'
                | b'L'
                | b'O'
                | b'o'
                | b'N'
                | b'n'
                | b'T'
                | b'A'
                | b'F'
                | b'f'
                | b'P'
                | b'V'
        )
    }

    #[test]
    fn every_icon_is_a_valid_16x16_palette_grid() {
        assert_eq!(Icon::ALL.len(), ART.len());
        for (index, &icon) in Icon::ALL.iter().enumerate() {
            assert_eq!(icon.index(), index, "{} index", icon.id());
            let image = image(icon);
            assert_eq!((image.width(), image.height()), (16, 16), "{}", icon.id());
            assert!(
                image.rgba().as_chunks::<4>().0.iter().any(|p| p[3] != 0),
                "{} is fully transparent",
                icon.id()
            );
            for (y, row) in ART[index].iter().enumerate() {
                assert_eq!(row.len(), 16, "{} row {y}", icon.id());
                for ch in row.bytes() {
                    assert!(
                        known_char(ch),
                        "{} row {y} unknown char {:?}",
                        icon.id(),
                        ch as char
                    );
                }
            }
        }
    }

    #[test]
    fn icons_are_distinct_and_have_disabled_variants() {
        let mut seen = Vec::new();
        for &icon in Icon::ALL {
            let rgba = image(icon).rgba().to_vec();
            assert!(
                !seen.contains(&rgba),
                "{} duplicates another icon",
                icon.id()
            );
            seen.push(rgba);
            let disabled = disabled_image(icon);
            assert_eq!((disabled.width(), disabled.height()), (16, 16));
            assert!(disabled.rgba().as_chunks::<4>().0.iter().any(|p| p[3] != 0));
            assert_ne!(
                image(icon).rgba(),
                disabled.rgba(),
                "{} disabled",
                icon.id()
            );
        }
    }
}
