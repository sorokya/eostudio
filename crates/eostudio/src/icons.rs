//! Original 16×16 application icon set in the Windows 2000 / classic Office
//! toolbar style.
//!
//! Every icon is a 16-row character grid drawn in code from one shared
//! palette ([`palette`]): dark navy outlines (not pure black), a top-left
//! highlight and bottom-right shadow pixels, and a few fixed accent colours.
//! Nothing is copied from another product. On a dark face only the outer dark
//! outline becomes a light gray-blue (or, for pure line icons, the whole line
//! does); the interior colours stay as drawn, and status signs and the small
//! category pictures stay untouched. Disabled images are generated from the
//! same art the Win2000 way: on a light face the art is reduced to three greys
//! with a white highlight copy one pixel down and right; on a dark face it is
//! one flat, weak grey.

use std::cell::Cell;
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
        b'J' => [30, 196, 66, 255],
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
    Pencil = 63,
    Line = 64,
    Rectangle = 65,
    RectangleFilled = 66,
    FlipHorizontal = 67,
    FlipVertical = 68,
    Fit = 69,
    LayerAdd = 70,
    LayerUp = 71,
    LayerDown = 72,
    LayerMergeDown = 73,
    Rename = 74,
    Move = 75,
    Walkability = 76,
    Interface = 77,
    Duplicate = 78,
    AlignLeft = 79,
    AlignCenter = 80,
    AlignRight = 81,
    AlignTop = 82,
    AlignMiddle = 83,
    AlignBottom = 84,
    SameWidth = 85,
    SameHeight = 86,
    SameSize = 87,
    SpaceAcross = 88,
    SpaceDown = 89,
    BringFront = 90,
    SendBack = 91,
    Arena = 92,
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
        Icon::Pencil,
        Icon::Line,
        Icon::Rectangle,
        Icon::RectangleFilled,
        Icon::FlipHorizontal,
        Icon::FlipVertical,
        Icon::Fit,
        Icon::LayerAdd,
        Icon::LayerUp,
        Icon::LayerDown,
        Icon::LayerMergeDown,
        Icon::Rename,
        Icon::Move,
        Icon::Walkability,
        Icon::Interface,
        Icon::Duplicate,
        Icon::AlignLeft,
        Icon::AlignCenter,
        Icon::AlignRight,
        Icon::AlignTop,
        Icon::AlignMiddle,
        Icon::AlignBottom,
        Icon::SameWidth,
        Icon::SameHeight,
        Icon::SameSize,
        Icon::SpaceAcross,
        Icon::SpaceDown,
        Icon::BringFront,
        Icon::SendBack,
        Icon::Arena,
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
            Icon::Pencil => "Pencil",
            Icon::Line => "Line",
            Icon::Rectangle => "Rectangle",
            Icon::RectangleFilled => "Filled Rectangle",
            Icon::FlipHorizontal => "Flip Horizontal",
            Icon::FlipVertical => "Flip Vertical",
            Icon::Fit => "Fit",
            Icon::LayerAdd => "Add Layer",
            Icon::LayerUp => "Move Layer Up",
            Icon::LayerDown => "Move Layer Down",
            Icon::LayerMergeDown => "Merge Down",
            Icon::Rename => "Rename",
            Icon::Move => "Move",
            Icon::Walkability => "Walkability",
            Icon::Interface => "Interface",
            Icon::Duplicate => "Duplicate",
            Icon::AlignLeft => "Align Left",
            Icon::AlignCenter => "Align Center",
            Icon::AlignRight => "Align Right",
            Icon::AlignTop => "Align Top",
            Icon::AlignMiddle => "Align Middle",
            Icon::AlignBottom => "Align Bottom",
            Icon::SameWidth => "Same Width",
            Icon::SameHeight => "Same Height",
            Icon::SameSize => "Same Size",
            Icon::SpaceAcross => "Space Across",
            Icon::SpaceDown => "Space Down",
            Icon::BringFront => "Bring to Front",
            Icon::SendBack => "Send to Back",
            Icon::Arena => "Arena",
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
            Icon::Pencil => "pencil",
            Icon::Line => "line",
            Icon::Rectangle => "rectangle",
            Icon::RectangleFilled => "rectangle_filled",
            Icon::FlipHorizontal => "flip_horizontal",
            Icon::FlipVertical => "flip_vertical",
            Icon::Fit => "fit",
            Icon::LayerAdd => "layer_add",
            Icon::LayerUp => "layer_up",
            Icon::LayerDown => "layer_down",
            Icon::LayerMergeDown => "layer_merge_down",
            Icon::Rename => "rename",
            Icon::Move => "move",
            Icon::Walkability => "walkability",
            Icon::Interface => "interface",
            Icon::Duplicate => "duplicate",
            Icon::AlignLeft => "align_left",
            Icon::AlignCenter => "align_center",
            Icon::AlignRight => "align_right",
            Icon::AlignTop => "align_top",
            Icon::AlignMiddle => "align_middle",
            Icon::AlignBottom => "align_bottom",
            Icon::SameWidth => "same_width",
            Icon::SameHeight => "same_height",
            Icon::SameSize => "same_size",
            Icon::SpaceAcross => "space_across",
            Icon::SpaceDown => "space_down",
            Icon::BringFront => "bring_front",
            Icon::SendBack => "send_back",
            Icon::Arena => "arena",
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
    ".#YYYYYYYYYYYY#.",
    ".#WLLLLLLLLLLW#.",
    ".#WWWWWWWWWWWW#.",
    ".#WWWWWWWWWWWW#.",
    ".#WWWWWWWWWWWW#.",
    ".#wwwwwwwwwwww#.",
    ".#wwwwwwwwwwww#.",
    ".#gggggggggggg#.",
    ".#gggggggggggg#.",
    "..############..",
    "................",
];

const ICON_SAVE: [&str; 16] = [
    "................",
    "..############..",
    ".#BBBBBBBBBBBB#.",
    ".#BccccccccccB#.",
    ".#Bc########cB#.",
    ".#Bc#WWWWWW#cB#.",
    ".#Bc#WllllW#cB#.",
    ".#Bc########cB#.",
    ".#BBBBBBBBBBBB#.",
    ".#BWWWWWWWWWWB#.",
    ".#BWllllllllWB#.",
    ".#BWlgggggglWB#.",
    ".#BWllllllllWB#.",
    ".#BWlgggggglWB#.",
    "..############..",
    "................",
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
    "......#.........",
    ".....#c#........",
    "....#cb#........",
    "...#cBb#........",
    "..#cBBb#######..",
    ".#cBBBBccccccc#.",
    ".#bBBBBbbbbbBb#.",
    "..#bBBb#####cb#.",
    "...#bBb#...#cb#.",
    "....#bb#...#cb#.",
    ".....#b#.###cb#.",
    "......#.#cccBb#.",
    "........#bbbbb#.",
    ".........#####..",
    "................",
];

const ICON_REDO: [&str; 16] = [
    "................",
    ".........#......",
    "........#c#.....",
    "........#cc#....",
    "........#cBc#...",
    "..#######cBBc#..",
    ".#cccccccBBBBc#.",
    ".#cBbbbbbBBBBb#.",
    ".#cb#####cBBb#..",
    ".#cb#...#cBb#...",
    ".#cb#...#cb#....",
    ".#cb###.#b#.....",
    ".#cBccc#.#......",
    ".#bbbbb#........",
    "..#####.........",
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
    ".##########.....",
    ".#wwwwwwww#.....",
    ".#wwwwwwww#.....",
    ".#www##########.",
    ".#www#WWWWWWWW#.",
    ".#www#WWWWWWWW#.",
    ".#www#WWWWWWWW#.",
    ".#www#WWWWWWWW#.",
    ".#www#WWWWWWWW#.",
    ".#www#WWWWWWWW#.",
    ".#www#WWWWWWWW#.",
    ".#####WWWWWWWW#.",
    ".....#WWWWWWWW#.",
    ".....##########.",
    "................",
];

const ICON_PASTE: [&str; 16] = [
    "................",
    ".....######.....",
    "....#llllll#....",
    "..###gggggg###..",
    "..#TTTTTTTTTT#..",
    "..#TWWWWWWWWT#..",
    "..#TWllllllWT#..",
    "..#TWlgggglWT#..",
    "..#TWllllllWT#..",
    "..#TWlgggglWT#..",
    "..#TWllllllWT#..",
    "..#TWWWWWWWWT#..",
    "..#TTTTTTTTTT#..",
    "..#TwwwwwwwwT#..",
    "..############..",
    "................",
];

const ICON_DELETE: [&str; 16] = [
    "................",
    "..##........##..",
    ".#pR#......#pr#.",
    "..#RR#....#pr#..",
    "...#RR#..#pr#...",
    "....#RR##pr#....",
    ".....#RRRr#.....",
    "......#Rr#......",
    ".....#prrR#.....",
    "....#pr##RR#....",
    "...#pr#..#RR#...",
    "..#pr#....#RR#..",
    ".#pr#......#RR#.",
    ".#r#........#r#.",
    "..#..........#..",
    "................",
];

const ICON_FIND: [&str; 16] = [
    "................",
    "....#####.......",
    "...#CCCCC#......",
    "..#CWWCCCC#.....",
    ".#CCWCCCCCC#....",
    ".#CCCCCCCCC#....",
    ".#CCCCCCCCc#....",
    ".#CCCCCCCcc#....",
    ".#CCCCCCccc#....",
    "..#CCCCccBB#....",
    "...#CCcccBBB#...",
    "....######BBb#..",
    "..........#bbb#.",
    "...........#bb#.",
    "............##..",
    "................",
];

const ICON_BUILD: [&str; 16] = [
    "................",
    ".....#########..",
    "....#lllllllll#.",
    "....#lgggggggd#.",
    "....#ddddddddd#.",
    ".....####Nn###..",
    ".......#Tn#.....",
    "......#Tn#......",
    ".....#Tn#.......",
    "....#Tn#........",
    "...#Tn#.........",
    "..#Tn#..........",
    ".#Tn#...........",
    "..##............",
    "................",
    "................",
];

const ICON_OPTIONS: [&str; 16] = [
    "................",
    "......####......",
    "...###llll###...",
    "..#ll#lggg#gg#..",
    "..#lglggggggg#..",
    "..##lglggggg##..",
    ".#llgl####gggd#.",
    ".#lggg#..#gggd#.",
    ".#lggg#..#gggd#.",
    ".#lggg####dgdd#.",
    "..##gggggdgd##..",
    "..#gggggggdgd#..",
    "..#gg#gggd#dd#..",
    "...###dddd###...",
    "......####......",
    "................",
];

const ICON_IMPORT: [&str; 16] = [
    "................",
    "................",
    "...####.........",
    "..#LLLL#...##...",
    "..#LLLL####EE#..",
    "..#LLLL###EGG#..",
    "..#LYY#EEEGGG#..",
    "..#LYY#eeeGGG#..",
    "..#LYYY###eGG#..",
    "..#LYYYYYY#ee#..",
    "..#LYYYYYYy##...",
    "..#LYYYYYYy#....",
    "..#wwwwwwwy#....",
    "...########.....",
    "................",
    "................",
];

const ICON_EXPORT: [&str; 16] = [
    "................",
    "................",
    "..####..........",
    ".#LLLL#.##......",
    ".#LLLL##EE#.....",
    ".#LLLLL#GGE##...",
    ".#LYYYY#GGGEE#..",
    ".#LYYYY#GGGee#..",
    ".#LYYYY#GGe##...",
    ".#LYYYY#ee#.....",
    ".#LYYYYY###.....",
    ".#LYYYYYYy#.....",
    ".#wwwwwwwy#.....",
    "..########......",
    "................",
    "................",
];

const ICON_GIT_COMMIT: [&str; 16] = [
    "................",
    "...#######......",
    "..#WWWWWWW#.....",
    ".#WWWWWWWW#.....",
    ".#WWlllWWWW#....",
    ".#WWlllllWWWE...",
    ".#WWWWWWWWWEGE..",
    ".#WWWWWWWWEGe...",
    ".#WWEEWWWEGe#...",
    ".#WWeGEWEGeW#...",
    ".#WWWeGEGeWW#...",
    ".#WWWWeGeWWW#...",
    ".#WWWWWeWWWW#...",
    ".#wwwwwwwwww#...",
    "..##########....",
    "................",
];

const ICON_GIT_PULL: [&str; 16] = [
    "................",
    "......####......",
    ".....#EEEE#.....",
    ".....#GGGG#.....",
    "....##GGGG##....",
    "...#EEGGGGEE#...",
    "....#eGGGGe#....",
    ".....#eGGe#.....",
    "......#ee#......",
    ".......##.......",
    "................",
    "..############..",
    ".#llllllllllll#.",
    ".#gBgBgggggggd#.",
    "..############..",
    "................",
];

const ICON_GIT_PUSH: [&str; 16] = [
    "................",
    ".......##.......",
    "......#EE#......",
    ".....#EGGE#.....",
    "....#EGGGGE#....",
    "...#EeGGGGeE#...",
    "....##GGGG##....",
    ".....#GGGG#.....",
    ".....#eeee#.....",
    "......####......",
    "................",
    "..############..",
    ".#llllllllllll#.",
    ".#gBgBgggggggd#.",
    "..############..",
    "................",
];

const ICON_GIT_FETCH: [&str; 16] = [
    "................",
    "......####......",
    ".....#EEEE#.....",
    ".....#GGGG#.....",
    "....##GGGG##....",
    "...#EEGGGGEE#...",
    "....#eGGGGe#....",
    ".....#eGGe#.....",
    "......#ee#......",
    ".......##.......",
    "................",
    "..##.##.##.##...",
    "..#.........#...",
    "..#.........#...",
    "..##.##.##.##...",
    "................",
];

const ICON_GIT_BRANCH: [&str; 16] = [
    "................",
    "...###....###...",
    "..#cBB#..#EGG#..",
    "..#BBB#..#GGG#..",
    "..#BBb#..#GGe#..",
    "...###...####...",
    "....#....#......",
    "....#..##.......",
    "....###.........",
    "....#...........",
    "...###..........",
    "..#cBB#.........",
    "..#BBB#.........",
    "..#BBb#.........",
    "...###..........",
    "................",
];

const ICON_GIT_SWITCH: [&str; 16] = [
    "................",
    "......####......",
    "....##EEEE##....",
    "...#EEGeGGEE##..",
    "..#EGee#eGGGEE#.",
    "..#GG##.#GGGG#..",
    ".#EGe#..#eGGe#..",
    ".#eecc#..#GG##..",
    "..##BB#..#eecc#.",
    "..#cBBc#..#cBb#.",
    "..#BBBB#.##BB#..",
    ".#cbBBBc#ccBb#..",
    "..##bbBBcBbb#...",
    "....##bbbb##....",
    "......####......",
    "................",
];

const ICON_GIT_HISTORY: [&str; 16] = [
    "................",
    ".....######.....",
    "....#cccBBB#....",
    "...#cWWWWWWB#...",
    "..#cWWWbbWWWB#..",
    ".#cWWWWbbWWWWB#.",
    ".#cWWWWbbWWWWB#.",
    ".#cWWWWbbbbbWB#.",
    ".#BWWWWbbbbbWb#.",
    ".#BWWWWWWWWWwb#.",
    ".#BWWWWWWWWwwb#.",
    "..#BWWWWWWwwb#..",
    "...#BWWWWwwb#...",
    "....#BBBbbb#....",
    ".....######.....",
    "................",
];

const ICON_GIT_INIT: [&str; 16] = [
    "................",
    "...........#....",
    "..........#L#...",
    ".........#YLY#..",
    "..####..#YLLYy#.",
    ".#LLLL#..#yyy#..",
    ".#LLLL####y#y#..",
    ".#LLLLLLYY#Y##..",
    ".#YYYYYYYYYYy#..",
    ".#YYYYYYYYYYy#..",
    ".#YYYYYYYYYYy#..",
    ".#YYYYYYYYYYy#..",
    ".#YYYYYYYYYYy#..",
    ".#yyyyyyyyyyy#..",
    "..###########...",
    "................",
];

const ICON_HELP: [&str; 16] = [
    "................",
    ".....######.....",
    "....#cccBBB#....",
    "...#cBWWWWBB#...",
    "..#cBWWBBWWBB#..",
    ".#cBBBBBBWWBBB#.",
    ".#cBBBBBWWBBBB#.",
    ".#cBBBBWWBBBBB#.",
    ".#BBBBBWWBBBBb#.",
    ".#BBBBBBBBBBBb#.",
    ".#BBBBBWWBBBBb#.",
    "..#BBBBWWBBBb#..",
    "...#BBBBBBBb#...",
    "....#BBBbbb#....",
    ".....######.....",
    "................",
];

const ICON_ABOUT: [&str; 16] = [
    "................",
    "..############..",
    ".#cccccccccccc#.",
    ".#cBBBBBBBBBBB#.",
    ".##############.",
    ".#WWWWWWWWWWWW#.",
    ".#WWWWWBBWWWWW#.",
    ".#WWWWWBBWWWWW#.",
    ".#WWWWWWWWWWWW#.",
    ".#WWWWWBBWWWWW#.",
    ".#WWWWWBBWWWWW#.",
    ".#WWWWWBBWWWWW#.",
    ".#wwwwwwwwwwww#.",
    ".#wwwwwwwwwwww#.",
    "..############..",
    "................",
];

const ICON_BRUSH: [&str; 16] = [
    "................",
    "...........###..",
    "..........#NNN#.",
    ".........#NNTN#.",
    ".........#NTTN#.",
    "........#ggggg#.",
    "........#gWlgd#.",
    ".......#gglgg#..",
    "......#ooOo#....",
    ".....#oOooO#....",
    "....#ooOoo#.....",
    "...#ooOoo#......",
    "..#ooOoo#.......",
    ".#ooOoo#........",
    ".#ooo#..........",
    "..###...........",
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
    "................",
    ".....##.........",
    "....#Bc##.......",
    "..k.#cBcB#......",
    ".k.#llcBcB##....",
    ".k.#lgggBcBc#...",
    ".k.#lggggdc##...",
    ".k#lgggggdd#c#..",
    "..klggggdd##c#..",
    ".#lkggggd##ccB#.",
    "..##kddd#.#BBB#.",
    "....##d#..#bbb#.",
    "......#....#b#..",
    "............#...",
    "................",
];

const ICON_EYEDROPPER: [&str; 16] = [
    "................",
    ".........####...",
    "........#RRRR#..",
    "........#RpRRR#.",
    "........#pRRRR#.",
    ".......#CkRRRr#.",
    "......#WkkkRr#..",
    ".....#WC#####...",
    "....#WC#........",
    "...#CC#.........",
    "..#CC#..........",
    ".#CC#...........",
    ".#C#............",
    ".#b#............",
    "..#.............",
    "................",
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
    ".....####.......",
    "...##WWWW##.....",
    "..#WWCCCCWW#....",
    ".#WCCC####CW#...",
    "..#c##CCCC##....",
    "...#CCccccCC#...",
    "..#Cccc####cC#..",
    "...#B##cccc##...",
    "....#ccBBBBcc#..",
    "...#cBBBBBBBBc#.",
    "....#bbBBBBbb#..",
    ".....##bbbb##...",
    ".......####.....",
    "................",
    "................",
];

const ICON_ZOOM_IN: [&str; 16] = [
    "................",
    "....#####.......",
    "...#CCCCC#......",
    "..#CWWCCCC#.....",
    ".#CCWCBBCCC#....",
    ".#CCCCBBCCC#....",
    ".#CCBBBBBCc#....",
    ".#CCBBBBBcc#....",
    ".#CCCCBBccc#....",
    "..#CCCCccBB#....",
    "...#CCcccBBB#...",
    "....######BBb#..",
    "..........#bbb#.",
    "...........#bb#.",
    "............##..",
    "................",
];

const ICON_ZOOM_OUT: [&str; 16] = [
    "................",
    "....#####.......",
    "...#CCCCC#......",
    "..#CWWCCCC#.....",
    ".#CCWCCCCCC#....",
    ".#CCCCCCCCC#....",
    ".#CBBBBBBBc#....",
    ".#CBBBBBBBc#....",
    ".#CCCCCCccc#....",
    "..#CCCCccBB#....",
    "...#CCcccBBB#...",
    "....######BBb#..",
    "..........#bbb#.",
    "...........#bb#.",
    "............##..",
    "................",
];

const ICON_ZOOM_ACTUAL: [&str; 16] = [
    "................",
    "....#####.......",
    "...#CCCCC#......",
    "..#CWWCCCC#.....",
    ".#CCWCBBCCC#....",
    ".#CCCBBBCCC#....",
    ".#CCCCBBCCc#....",
    ".#CCCCBBCcc#....",
    ".#CCCBBBBcc#....",
    "..#CCCCccBB#....",
    "...#CCcccBBB#...",
    "....######BBb#..",
    "..........#bbb#.",
    "...........#bb#.",
    "............##..",
    "................",
];

const ICON_BACK: [&str; 16] = [
    "................",
    ".......#........",
    "......#E#.......",
    ".....#EG#.......",
    "....#EGG#.......",
    "...#EGGG######..",
    "..#EGGGGEEEEEE#.",
    ".#EGGGGGGGGGGG#.",
    "..#eGGGGeeeeee#.",
    "...#eGGG######..",
    "....#eGG#.......",
    ".....#eG#.......",
    "......#e#.......",
    ".......#........",
    "................",
    "................",
];

const ICON_FORWARD: [&str; 16] = [
    "................",
    "........#.......",
    ".......#E#......",
    ".......#GE#.....",
    ".......#GGE#....",
    "..######GGGE#...",
    ".#EEEEEEGGGGE#..",
    ".#GGGGGGGGGGGE#.",
    ".#eeeeeeGGGGe#..",
    "..######GGGe#...",
    ".......#GGe#....",
    ".......#Ge#.....",
    ".......#e#......",
    "........#.......",
    "................",
    "................",
];

const ICON_EYE: [&str; 16] = [
    "................",
    "................",
    "................",
    ".....######.....",
    "...##WWWWWW##...",
    "..#WWWbbbbWWW#..",
    ".#WWWbWcccbWWW#.",
    ".#WWWbc##cbWWW#.",
    ".#WWWbc##bbWWW#.",
    ".#wwWbccccbWWW#.",
    "..#wwwbbbbwww#..",
    "...##wwwwww##...",
    ".....######.....",
    "................",
    "................",
    "................",
];

const ICON_EYE_HIDDEN: [&str; 16] = [
    "................",
    "................",
    "..RR............",
    "...RR######.....",
    "...#RRlllll##...",
    "..#llRRdddlll#..",
    ".#llldRRdddlll#.",
    ".#lllddRRddlll#.",
    ".#llldd#RRdlll#.",
    ".#gggddddRRggg#.",
    "..#gggddddRRg#..",
    "...##ggggggRR...",
    ".....######.RR..",
    ".............RR.",
    "................",
    "................",
];

const ICON_ERROR: [&str; 16] = [
    "................",
    ".....######.....",
    "....#pppRRR#....",
    "...#pRRRRRRR#...",
    "..#pWRRRRRWRR#..",
    ".#pRRWRRRWRRRR#.",
    ".#pRRRWRWRRRRR#.",
    ".#pRRRRWRRRRRR#.",
    ".#RRRRWRWRRRRr#.",
    ".#RRRWRRRWRRRr#.",
    ".#RRWRRRRRWRRr#.",
    "..#RRRRRRRRRr#..",
    "...#RRRRRRRr#...",
    "....#RRRrrr#....",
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
    "..#YYYYYYYYYY#..",
    ".#YYYYY##YYYYY#.",
    ".#YYYYY##YYYYY#.",
    ".#YyyyyyyyyyyY#.",
    "..#yyyyyyyyyy#..",
    "...##########...",
    "................",
];

const ICON_INFO: [&str; 16] = [
    "................",
    ".....######.....",
    "....#cccBBB#....",
    "...#cBBBBBBB#...",
    "..#cBBBWWBBBB#..",
    ".#cBBBBWWBBBBB#.",
    ".#cBBBBBBBBBBB#.",
    ".#cBBBBWWBBBBB#.",
    ".#BBBBBWWBBBBb#.",
    ".#BBBBBWWBBBBb#.",
    ".#BBBBBWWBBBBb#.",
    "..#BBBBBBBBBb#..",
    "...#BBBBBBBb#...",
    "....#BBBbbb#....",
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
    "....###.........",
    "...#ATT##.......",
    "...#TWWNN#......",
    "...#WWW#N#..##..",
    "..#WkWWF####WW#.",
    ".#pWWWWFWWWWWl#.",
    ".#lWWWWWWWWWWl#.",
    ".#ll#WWWWWWWWl#.",
    ".#g##WWWWWWWWl#.",
    "..#ll#llllllll#.",
    "..#WW#WW#WW#Wl#.",
    "..#WW#WW#WW#Wl#.",
    "..#dd#dd#dd#dd#.",
    "...##.##.##.##..",
    "................",
];

const ICON_SPELLS: [&str; 16] = [
    "................",
    "...........#....",
    "..........#L#...",
    ".........#LLY#..",
    "........#LLWyy#.",
    ".........#Yyy#..",
    ".......##.#L#...",
    "......#WW#.#....",
    ".....#Tn#.......",
    "....#Tn#........",
    "...#Tn#.........",
    "..#Tn#..........",
    ".#Tn#...........",
    "..##............",
    "................",
    "................",
];

const ICON_CLASSES: [&str; 16] = [
    "................",
    ".......##.......",
    "....###Wl###....",
    "...#cc#Wl#BB#...",
    "..#cBB#Wl#BBB#..",
    ".#cBBB#Wl#BBBB#.",
    ".#cBBB#Wl#BBBB#.",
    ".#cBBB#Wl#BBBB#.",
    "..#cBB#Wl#BBB#..",
    "..#BBB#Wl#BBB#..",
    "...###LYYY###...",
    "....#B#Nn#B#....",
    ".....##Nn##.....",
    "......#Yy#......",
    ".......##.......",
    "................",
];

const ICON_SHOPS: [&str; 16] = [
    "................",
    "..############..",
    ".#ppWWppWWppWW#.",
    ".#RRWWRRWWRRWW#.",
    ".#rrwwrrwwrrww#.",
    "..############..",
    ".#Tf##LLY#A#Tf#.",
    ".#Tf#LLYYy##Tf#.",
    ".#Tf#LYyYy##Tf#.",
    ".#Tf#YYYyy##Tf#.",
    ".#Tf##Yyy#T#Tf#.",
    "..############..",
    ".#AAAAAAAATTTT#.",
    ".#TTTTTTTTffff#.",
    "..############..",
    "................",
];

const ICON_INNS: [&str; 16] = [
    "................",
    "................",
    "..##............",
    ".#Af#...........",
    ".#Af#...........",
    ".#Af###.........",
    ".#A#WWW#....##..",
    ".#A#WWW#####TT#.",
    ".#A#ww#ppppp#T#.",
    ".#A####RRRrr#T#.",
    ".#A#ww#RRRrr#T#.",
    ".#Af###RRRrr#T#.",
    ".#Tf#..#####TT#.",
    ".#Tf#......#TT#.",
    "..##........##..",
    "................",
];

const ICON_SKILL_MASTERS: [&str; 16] = [
    "................",
    "......####......",
    "....##cccB##....",
    "..##ccBBBBBB##..",
    ".#ccBBBLYyBBBB#.",
    "..##bbBYBByb##..",
    "....##bbbb#y....",
    "...#BB####BBy...",
    "....#BBBBBB#y...",
    "....#bbbbbb###..",
    ".....######LYY#.",
    "..........#YyY#.",
    "..........#YYy#.",
    "...........###..",
    "................",
    "................",
];

const ICON_DROPS: [&str; 16] = [
    "................",
    ".....######.....",
    "....#AAAAAT#....",
    "...#AAAAATTT#...",
    "....#ANNNNT#....",
    "....##Nnnn##....",
    "...#AATTTTTT#...",
    "..#AATTTTTTTT#..",
    ".#AATTTTTTTTTT#.",
    ".#ATTTTTTTTTTT#.",
    ".#TTTTTTTTTTTT#.",
    "..#TTTTTTTTTT#..",
    "..#TTTTTTTTTf#..",
    "...#ffffffff#...",
    "....########....",
    "................",
];

const ICON_TALK: [&str; 16] = [
    "................",
    "....########....",
    "...#WWWWWWWW#...",
    "..#WWWWWWWWWW#..",
    ".#WWWWWWWWWWWW#.",
    ".#wWBBWBBWBBWw#.",
    ".#wWBBWBBWBBWw#.",
    ".#wWWWWWWWWWWw#.",
    ".#wWWWWWWWWWWw#.",
    ".#wwwwwwwwwwww#.",
    "..#wwwwwwwwww#..",
    "...#www######...",
    "...#ww#.........",
    "...#w#..........",
    "....#...........",
    "................",
];

const ICON_MAPS: [&str; 16] = [
    "................",
    "......####......",
    ".....#EEEE#.....",
    "..####EEEE####..",
    ".#GGGeEEEeGRRG#.",
    ".#GGGeEEEeGrRG#.",
    ".#GGGeEEEebbGG#.",
    ".#GGGeEEbbGGGG#.",
    ".#GGGeEbEeGGGG#.",
    ".#GGGbbEEeGGGG#.",
    ".#GGbeEEEeGGGG#.",
    ".#GbGeEEEeGGGG#.",
    "..####EEEE####..",
    ".....#EEEE#.....",
    "......####......",
    "................",
];

const ICON_QUESTS: [&str; 16] = [
    "................",
    "..############..",
    ".#LfAAAAAAAAAA#.",
    ".#NATTTTTTTfNf#.",
    "..############..",
    "...#AWWWWWWA#...",
    "...#ANNNNNWA#...",
    "...#AWWWWWWA#...",
    "...#ANNNNNNA#...",
    "...#AWWWWRRA#...",
    "...#AffffRpA#...",
    "..############..",
    ".#fATTTTTTTTAN#.",
    ".#fNfffffffNfN#.",
    "..############..",
    "................",
];

const ICON_GRAPHICS: [&str; 16] = [
    "................",
    "..############..",
    ".#AAAAAAAAAAAf#.",
    ".#ACCCCCCLYYCf#.",
    ".#ACCCCCCYYYCf#.",
    ".#ACCECCCYyyCf#.",
    ".#ACECeCCCCCCf#.",
    ".#AEGGGeCCCCCf#.",
    ".#AEGGGGeCGCCf#.",
    ".#AEGGGGGEGeCf#.",
    ".#AEGGGGEGGeef#.",
    ".#AEGGGGGGGeef#.",
    ".#AGGGGGGGGeef#.",
    ".#ffffffffffff#.",
    "..############..",
    "................",
];

const ICON_STRINGS: [&str; 16] = [
    "................",
    "...##########...",
    "..#WWWWWWWWWW#..",
    "..#WWWBWWWWWW#..",
    "..#WWBWBWWWBB#..",
    "..#WBWWWBWWWB#..",
    "..#WBBBBBWBBB#..",
    "..#WBWWWBWBWB#..",
    "..#WBWWWBWBBB#..",
    "..#WWWWWWWWWW#..",
    "..#WllllllllW#..",
    "..#WWWWWWWWWW#..",
    "..#wllllllllw#..",
    "..#wwwwwwwwww#..",
    "...##########...",
    "................",
];

const ICON_HELP_PAGES: [&str; 16] = [
    "................",
    "...#########....",
    "..#ccccccccc##..",
    "..#bBBWWWWBBll#.",
    "..#bBWWBBWWBWW#.",
    "..#bBBBBBWWBll#.",
    "..#bBBBBWWBBWW#.",
    "..#bBBBWWBBBll#.",
    "..#bBBBWWBBBWW#.",
    "..#bBBBBBBBBll#.",
    "..#bBBBWWBBBWW#.",
    "..#bBBBWWBBBll#.",
    "..#bBBBBBBBBWW#.",
    "..#bBBBBBBBB##..",
    "...#########....",
    "................",
];

const ICON_SCHEMAS: [&str; 16] = [
    "................",
    "..############..",
    ".#cccc#ccc#ccc#.",
    ".#BBBB#BBB#BBB#.",
    ".#BBBB#BBB#BBB#.",
    ".##############.",
    ".#WWWW#WWW#WWW#.",
    ".#WWWW#WWW#WWW#.",
    ".#WWWW#WWW#WWW#.",
    ".##############.",
    ".#WWWW#WWW#WWW#.",
    ".#WWWW#WWW#WWW#.",
    ".#WWWW#WWW#WWW#.",
    ".#wwww#www#www#.",
    "..############..",
    "................",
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
    "..#wwwwwwwwww#..",
    "...#gggggggg#...",
    "....########....",
    "................",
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

const ICON_PENCIL: [&str; 16] = [
    "................",
    ".............##.",
    "............#YY#",
    "...........#YYy#",
    "..........#YYy#.",
    ".........#YYy#..",
    "........#YYy#...",
    ".......#YYy#....",
    "......#YYy#.....",
    ".....#YYy#......",
    "....#YYy#.......",
    "...#YAT#........",
    "..#ATk#.........",
    ".#Ak#...........",
    ".#k#............",
    "................",
];

const ICON_LINE: [&str; 16] = [
    "................",
    "................",
    ".............##.",
    "............#BB#",
    "............#BB#",
    "...........#BB#.",
    "..........#BB#..",
    ".........#BB#...",
    "........#BB#....",
    ".......#BB#.....",
    "......#BB#......",
    ".....#BB#.......",
    "....#BB#........",
    "..#BB#..........",
    ".#BB#...........",
    ".##.............",
];

const ICON_RECTANGLE: [&str; 16] = [
    "................",
    "................",
    "..############..",
    "..#BBBBBBBBBB#..",
    "..#B........B#..",
    "..#B........B#..",
    "..#B........B#..",
    "..#B........B#..",
    "..#B........B#..",
    "..#B........B#..",
    "..#B........B#..",
    "..#B........B#..",
    "..#B........B#..",
    "..#BBBBBBBBBB#..",
    "..############..",
    "................",
];

const ICON_RECTANGLE_FILLED: [&str; 16] = [
    "................",
    "................",
    "..############..",
    "..#BBBBBBBBBB#..",
    "..#BccccccccB#..",
    "..#BccccccccB#..",
    "..#BccccccccB#..",
    "..#BccccccccB#..",
    "..#BccccccccB#..",
    "..#BccccccccB#..",
    "..#BccccccccB#..",
    "..#BccccccccB#..",
    "..#BccccccccB#..",
    "..#BbbbbbbbbB#..",
    "..############..",
    "................",
];

const ICON_FLIP_HORIZONTAL: [&str; 16] = [
    "................",
    ".......##.......",
    "...#...##...#...",
    "..#B#..##..#B#..",
    ".#BB#..##..#BB#.",
    ".#BB#..##..#BB#.",
    "#BBB#..##..#BBB#",
    "#BBB#..##..#BBB#",
    ".#BB#..##..#BB#.",
    ".#BB#..##..#BB#.",
    "..#B#..##..#B#..",
    "...#...##...#...",
    ".......##.......",
    "................",
    "................",
    "................",
];

const ICON_FLIP_VERTICAL: [&str; 16] = [
    "................",
    ".......##.......",
    "......#BB#......",
    ".....#BBBB#.....",
    "....#BBBBBB#....",
    "....#BBBBBB#....",
    "...#BBBBBBBB#...",
    "################",
    "################",
    "...#BBBBBBBB#...",
    "....#BBBBBB#....",
    "....#BBBBBB#....",
    ".....#BBBB#.....",
    "......#BB#......",
    ".......##.......",
    "................",
];

const ICON_FIT: [&str; 16] = [
    "BB............BB",
    "BB............BB",
    "..B..........B..",
    "...B........B...",
    "....########....",
    "....#WWWWWW#....",
    "....#WWWWWW#....",
    "....#WWWWWW#....",
    "....#WWWWWW#....",
    "....#WWWWWW#....",
    "....#WWWWWW#....",
    "....########....",
    "...B........B...",
    "..B..........B..",
    "BB............BB",
    "BB............BB",
];

const ICON_LAYER_ADD: [&str; 16] = [
    "................",
    "..#########.....",
    "..#WWWWWWW#.....",
    "..#WWWWWWW#.....",
    "..#WWWWWWW#.....",
    "..#WWWWWWW#.....",
    "..#WWWWWWW#.....",
    "..#WWWWWWWJJJ...",
    "..#WWWWWWWJJJ...",
    "..#WWWWWWWJJJ...",
    "..#wwwwwJJJJJJJ.",
    "..######JJJJJJJ.",
    "........JJJJJJJ.",
    "..........JJJ...",
    "................",
    "................",
];

const ICON_LAYER_UP: [&str; 16] = [
    "................",
    ".......##.......",
    "......#BB#......",
    ".....#BBBB#.....",
    "....#BBBBBB#....",
    "...#BBBBBBBB#...",
    "..#BBBBBBBBBB#..",
    ".#BBBBBBBBBBBB#.",
    "....#BBBBBB#....",
    "....#BBBBBB#....",
    "....#BBBBBB#....",
    "....#BBBBBB#....",
    "....#BBBBBB#....",
    "....#BBBBBB#....",
    "....########....",
    "................",
];

const ICON_LAYER_DOWN: [&str; 16] = [
    "................",
    "....########....",
    "....#BBBBBB#....",
    "....#BBBBBB#....",
    "....#BBBBBB#....",
    "....#BBBBBB#....",
    "....#BBBBBB#....",
    "....#BBBBBB#....",
    ".#BBBBBBBBBBBB#.",
    "..#BBBBBBBBBB#..",
    "...#BBBBBBBB#...",
    "....#BBBBBB#....",
    ".....#BBBB#.....",
    "......#BB#......",
    ".......##.......",
    "................",
];

const ICON_LAYER_MERGE_DOWN: [&str; 16] = [
    "................",
    "..############..",
    "..#WWWWWWWWWW#..",
    "..#wwwwwwwwww#..",
    "..############..",
    ".......BB.......",
    ".......BB.......",
    ".......BB.......",
    "....BBBBBBBB....",
    ".....BBBBBB.....",
    "......BBBB......",
    ".......BB.......",
    "..############..",
    "..#WWWWWWWWWW#..",
    "..############..",
    "................",
];

const ICON_RENAME: [&str; 16] = [
    "................",
    "..############..",
    "..#WWWWWWWWWW#..",
    "..#W###WWBBWW#..",
    "..#W#W#WBBWWW#..",
    "..#W###WBBWWW#..",
    "..#W#W#WBBWWW#..",
    "..#W#W#WBBWWW#..",
    "..#WWWWWWWWWW#..",
    "..#WWWWWWWWBB#..",
    "..#wwwwwwwwBB#..",
    "..#wwwwwwwwBB#..",
    "..############..",
    "................",
    "................",
    "................",
];

const ICON_MOVE: [&str; 16] = [
    "................",
    ".......BB.......",
    "......BBBB......",
    ".....BBBBBB.....",
    ".......BB.......",
    "...B...BB...B...",
    "..B....BB....B..",
    ".B..BBBBBBBB..B.",
    ".B..BBBBBBBB..B.",
    "..B....BB....B..",
    "...B...BB...B...",
    ".......BB.......",
    ".....BBBBBB.....",
    "......BBBB......",
    ".......BB.......",
    "................",
];

const ICON_WALKABILITY: [&str; 16] = [
    "................",
    "...##...........",
    "..####..........",
    ".#GGGG#.........",
    ".#GEEG#...##....",
    ".#GEEG#..####...",
    ".#GGGG#.#GGGG#..",
    "..####..#GEEG#..",
    "...##...#GEEG#..",
    "........#GGGG#..",
    "..#GG#...####...",
    "..#GG#....##....",
    "...##...........",
    ".........#GG#...",
    ".........#GG#...",
    "..........##....",
];

/// The character grids in [`Icon`] order.
const ICON_ALIGN_LEFT: [&str; 16] = [
    "................",
    "................",
    "..Y.............",
    "..Y.BBBBBBBBBBB.",
    "..Y.BBBBBBBBBBB.",
    "..Y.............",
    "..Y.............",
    "..Y.BBBBBBB.....",
    "..Y.BBBBBBB.....",
    "..Y.............",
    "..Y.............",
    "..Y.BBBBBBBBB...",
    "..Y.BBBBBBBBB...",
    "..Y.............",
    "................",
    "................",
];

const ICON_ALIGN_CENTER: [&str; 16] = [
    "................",
    "................",
    "........Y.......",
    "..BBBBBBBBBBB...",
    "..BBBBBBBBBBB...",
    "........Y.......",
    "........Y.......",
    "....BBBBBBB.....",
    "....BBBBBBB.....",
    "........Y.......",
    "........Y.......",
    "...BBBBBBBBB....",
    "...BBBBBBBBB....",
    "........Y.......",
    "................",
    "................",
];

const ICON_ALIGN_RIGHT: [&str; 16] = [
    "................",
    "................",
    ".............Y..",
    "..BBBBBBBBBBBY..",
    "..BBBBBBBBBBBY..",
    ".............Y..",
    ".............Y..",
    ".....BBBBBBB.Y..",
    ".....BBBBBBB.Y..",
    ".............Y..",
    ".............Y..",
    "...BBBBBBBBB.Y..",
    "...BBBBBBBBB.Y..",
    ".............Y..",
    "................",
    "................",
];

const ICON_ALIGN_TOP: [&str; 16] = [
    "................",
    "................",
    "..YYYYYYYYYYYY..",
    "................",
    "................",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB......BB...",
    "...BB......BB...",
    "...BB...........",
    "................",
];

const ICON_ALIGN_MIDDLE: [&str; 16] = [
    "................",
    "................",
    "...BB...........",
    "...BB......BB...",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "..YBBYYBBYYBBY..",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB......BB...",
    "...BB...........",
    "................",
    "................",
    "................",
];

const ICON_ALIGN_BOTTOM: [&str; 16] = [
    "................",
    "................",
    "...BB......BB...",
    "...BB......BB...",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB..BB..BB...",
    "...BB......BB...",
    "...........BB...",
    "...........BB...",
    "..YYYYYYYYYBBY..",
    "................",
    "................",
];

const ICON_SAME_WIDTH: [&str; 16] = [
    "................",
    "................",
    "..############..",
    "..#cccccccccc#..",
    "..#cccccccccc#..",
    "..############..",
    "................",
    "................",
    "................",
    "..############..",
    "..#BBBBBBBBBB#..",
    "..#BBBBBBBBBB#..",
    "..#BBBBBBBBBB#..",
    "..############..",
    "................",
    "................",
];

const ICON_SAME_HEIGHT: [&str; 16] = [
    "................",
    "................",
    "..####....####..",
    "..#cc#....#BB#..",
    "..#cc#....#BB#..",
    "..#cc#....#BB#..",
    "..#cc#....#BB#..",
    "..#cc#....#BB#..",
    "..#cc#....#BB#..",
    "..#cc#....#BB#..",
    "..#cc#....#BB#..",
    "..#cc#....#BB#..",
    "..#cc#....#BB#..",
    "..####....####..",
    "................",
    "................",
];

const ICON_SAME_SIZE: [&str; 16] = [
    "................",
    "................",
    "................",
    ".........######.",
    ".........#BBBB#.",
    ".........#BBBB#.",
    ".######..#BBBB#.",
    ".#cccc#..#BBBB#.",
    ".#cccc#..######.",
    ".#cccc#.........",
    ".#cccc#.........",
    ".######.........",
    "................",
    "................",
    "................",
    "................",
];

const ICON_SPACE_ACROSS: [&str; 16] = [
    "................",
    "................",
    "................",
    "..###..###..###.",
    "..#B#..#B#..#B#.",
    "..#B#..#B#..#B#.",
    "..#B#..#B#..#B#.",
    "..#B#..#B#..#B#.",
    "..#B#..#B#..#B#.",
    "..#B#..#B#..#B#.",
    "..#B#..#B#..#B#.",
    "..#B#..#B#..#B#.",
    "..###..###..###.",
    "................",
    "..ggggggggggggg.",
    "................",
];

const ICON_SPACE_DOWN: [&str; 16] = [
    "................",
    "................",
    "...##########.g.",
    "...#BBBBBBBB#.g.",
    "...##########.g.",
    "..............g.",
    "..............g.",
    "...##########.g.",
    "...#BBBBBBBB#.g.",
    "...##########.g.",
    "..............g.",
    "..............g.",
    "...##########.g.",
    "...#BBBBBBBB#.g.",
    "...##########.g.",
    "................",
];

const ICON_BRING_FRONT: [&str; 16] = [
    "................",
    "................",
    "..gggggggg......",
    "..gllllllg......",
    "..gllllllg......",
    "..gllllllg......",
    "..glll########..",
    "..glll#cccccc#..",
    "..glll#cccccc#..",
    "..gggg#BBBBBB#..",
    "......#BBBBBB#..",
    "......#BBBBBB#..",
    "......#BBBBBB#..",
    "......########..",
    "................",
    "................",
];

const ICON_SEND_BACK: [&str; 16] = [
    "................",
    "................",
    "..########......",
    "..#BBBBBB#......",
    "..#BBBBBB#......",
    "..#BBBBBB#......",
    "..#BBBgggggggg..",
    "..#BBBgggggggg..",
    "..#BBBgllllllg..",
    "..####gllllllg..",
    "......gllllllg..",
    "......gllllllg..",
    "......gllllllg..",
    "......gggggggg..",
    "................",
    "................",
];

const ICON_ARENA: [&str; 16] = [
    "................",
    "#W#..........#W#",
    "#WW#........#WW#",
    ".#WW#......#WW#.",
    ".#WW#......#WW#.",
    "..#WW#....#WW#..",
    "..#WW#....#WW#..",
    "...#WW#..#WW#...",
    "...#WW#..#WW#...",
    "....#WW##WW#....",
    "....#WWWWWW#....",
    "....#yy##yy#....",
    "...#yNNyyNNy#...",
    "...#y#....#y#...",
    "....#......#....",
    "................",
];

const ICON_DUPLICATE: [&str; 16] = [
    "................",
    "................",
    "..########......",
    "..#WWWWWW#......",
    "..#WWWWWW#......",
    "..#WWWWWW#......",
    "..#WWW#########.",
    "..#WWW#BBBBBBB#.",
    "..#WWW#BBBBBBB#.",
    "..#####ccccccc#.",
    "......#ccccccc#.",
    "......#ccccccc#.",
    "......#ccccccc#.",
    "......#ccccccc#.",
    "......#########.",
    "................",
];

const ICON_INTERFACE: [&str; 16] = [
    "................",
    "................",
    ".##############.",
    ".#BBBBBBBBBBBB#.",
    ".#BBBBBBBBBBBB#.",
    ".#WWWWWWWWWWWW#.",
    ".#WWWWWWWWWWWW#.",
    ".#W####WgggggW#.",
    ".#W#YY#WgggggW#.",
    ".#W####WWWWWWW#.",
    ".#WWWWWWWWWWWW#.",
    ".#W##########W#.",
    ".#W##########W#.",
    ".##############.",
    "................",
    "................",
];

const ART: [&[&str; 16]; 93] = [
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
    &ICON_PENCIL,
    &ICON_LINE,
    &ICON_RECTANGLE,
    &ICON_RECTANGLE_FILLED,
    &ICON_FLIP_HORIZONTAL,
    &ICON_FLIP_VERTICAL,
    &ICON_FIT,
    &ICON_LAYER_ADD,
    &ICON_LAYER_UP,
    &ICON_LAYER_DOWN,
    &ICON_LAYER_MERGE_DOWN,
    &ICON_RENAME,
    &ICON_MOVE,
    &ICON_WALKABILITY,
    &ICON_INTERFACE,
    &ICON_DUPLICATE,
    &ICON_ALIGN_LEFT,
    &ICON_ALIGN_CENTER,
    &ICON_ALIGN_RIGHT,
    &ICON_ALIGN_TOP,
    &ICON_ALIGN_MIDDLE,
    &ICON_ALIGN_BOTTOM,
    &ICON_SAME_WIDTH,
    &ICON_SAME_HEIGHT,
    &ICON_SAME_SIZE,
    &ICON_SPACE_ACROSS,
    &ICON_SPACE_DOWN,
    &ICON_BRING_FRONT,
    &ICON_SEND_BACK,
    &ICON_ARENA,
];

/// Light gray-blue outline for icons on a dark face; at least 5:1 against
/// the darkest themes' faces.
const DARK_OUTLINE: [u8; 4] = [176, 196, 220, 255];
/// Flat, clearly weaker grey for disabled icons on a dark face.
const DARK_DISABLED: [u8; 4] = [112, 116, 122, 255];
/// Palette luminance below which a pixel counts as a dark outline pixel.
const DARK_OUTLINE_LUMA: u32 = 115;

fn pixel_luma(pixel: [u8; 4]) -> u32 {
    (299 * u32::from(pixel[0]) + 587 * u32::from(pixel[1]) + 114 * u32::from(pixel[2])) / 1000
}

/// Status signs and the small category pictures are kept exactly as drawn on
/// a dark face.
fn kept_on_dark(icon: Icon) -> bool {
    matches!(
        icon,
        Icon::Error
            | Icon::Warning
            | Icon::Info
            | Icon::Items
            | Icon::Npcs
            | Icon::Spells
            | Icon::Classes
            | Icon::Shops
            | Icon::Inns
            | Icon::SkillMasters
            | Icon::Drops
            | Icon::Talk
            | Icon::Maps
            | Icon::Quests
            | Icon::Graphics
            | Icon::Strings
            | Icon::HelpPages
            | Icon::Schemas
            | Icon::Formulas
            | Icon::Arena
            | Icon::Default
    )
}

fn is_pure_line_icon(rows: &[&str; 16]) -> bool {
    let mut opaque = 0;
    for row in rows {
        for ch in row.bytes() {
            let pixel = palette(ch);
            if pixel[3] == 0 {
                continue;
            }
            opaque += 1;
            if pixel_luma(pixel) >= DARK_OUTLINE_LUMA {
                return false;
            }
        }
    }
    opaque > 0
}

fn touches_outside(rows: &[&str; 16], x: usize, y: usize) -> bool {
    for dy in -1i32..=1 {
        for dx in -1i32..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            if nx < 0 || ny < 0 || nx >= 16 || ny >= 16 {
                return true;
            }
            if rows[ny as usize].as_bytes()[nx as usize] == b'.' {
                return true;
            }
        }
    }
    false
}

fn render(icon: Icon, dark_face: bool) -> Image {
    let rows = ART[icon.index()];
    let pure_lines = dark_face && !kept_on_dark(icon) && is_pure_line_icon(rows);
    let recolor_outline = dark_face && !kept_on_dark(icon) && !pure_lines;
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for (y, row) in rows.iter().enumerate() {
        debug_assert_eq!(row.len(), 16);
        for (x, ch) in row.bytes().enumerate() {
            let pixel = palette(ch);
            let output = if pixel[3] == 0 {
                pixel
            } else if pure_lines
                || (recolor_outline
                    && pixel_luma(pixel) < DARK_OUTLINE_LUMA
                    && touches_outside(rows, x, y))
            {
                DARK_OUTLINE
            } else {
                pixel
            };
            rgba.extend_from_slice(&output);
        }
    }
    Image::from_rgba(16, 16, rgba).expect("static 16×16 icon grid is valid")
}

fn render_disabled(icon: Icon, dark_face: bool) -> Image {
    let rows = ART[icon.index()];
    if dark_face {
        let mut rgba = Vec::with_capacity(16 * 16 * 4);
        for row in rows {
            for ch in row.bytes() {
                let pixel = palette(ch);
                rgba.extend_from_slice(if pixel[3] == 0 {
                    &pixel
                } else {
                    &DARK_DISABLED
                });
            }
        }
        return Image::from_rgba(16, 16, rgba).expect("static 16×16 disabled icon grid is valid");
    }
    let mut mask = [[false; 16]; 16];
    let mut pixels = vec![[0u8; 4]; 16 * 16];
    let dark = [112, 112, 120, 255];
    let mid = [158, 158, 164, 255];
    let light = [196, 196, 192, 255];
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.bytes().enumerate() {
            let pixel = palette(ch);
            if pixel[3] < 0x80 {
                continue;
            }
            let luma = pixel_luma(pixel);
            // Pure white drops out like the Win2000 button background; every
            // other pixel keeps its tone in three greys so outlines and inner
            // lines stay readable in the embossed disabled icon.
            if luma > 252 {
                continue;
            }
            mask[y][x] = true;
            pixels[y * 16 + x] = if luma < 70 {
                dark
            } else if luma < 135 {
                mid
            } else {
                light
            };
        }
    }
    let highlight = [0xff, 0xff, 0xff, 0xff];
    // bevel paints the highlight copy first, then the grey pixels on top.
    for y in 0..16 {
        for x in 0..16 {
            if mask[y][x] && y + 1 < 16 && x + 1 < 16 && !mask[y + 1][x + 1] {
                pixels[(y + 1) * 16 + (x + 1)] = highlight;
            }
        }
    }
    let rgba = pixels.into_iter().flatten().collect();
    Image::from_rgba(16, 16, rgba).expect("static 16×16 disabled icon grid is valid")
}

thread_local! {
    static DARK_FACE: Cell<bool> = const { Cell::new(false) };
}

/// Chooses the light or dark-face icon variant for subsequent image lookups on
/// this UI thread.
pub fn set_dark_face(dark: bool) {
    DARK_FACE.with(|face| face.set(dark));
}

/// Whether icon lookups currently draw the dark-face variant.
pub fn dark_face() -> bool {
    DARK_FACE.with(Cell::get)
}

static IMAGES: OnceLock<Vec<Image>> = OnceLock::new();
static DARK_IMAGES: OnceLock<Vec<Image>> = OnceLock::new();
static DISABLED_IMAGES: OnceLock<Vec<Image>> = OnceLock::new();
static DARK_DISABLED_IMAGES: OnceLock<Vec<Image>> = OnceLock::new();

/// The 16×16 image for `icon`, light-face or dark-face from the active UI setting.
pub fn image(icon: Icon) -> Image {
    image_for(icon, dark_face())
}

/// The 16×16 image for `icon` for a light or dark face.
pub fn image_for(icon: Icon, dark: bool) -> Image {
    let images = if dark {
        DARK_IMAGES.get_or_init(|| Icon::ALL.iter().copied().map(|i| render(i, true)).collect())
    } else {
        IMAGES.get_or_init(|| {
            Icon::ALL
                .iter()
                .copied()
                .map(|i| render(i, false))
                .collect()
        })
    };
    images[icon.index()].clone()
}

/// The disabled, embossed-grey variant for `icon`, light-face or dark-face from
/// the active UI setting.
pub fn disabled_image(icon: Icon) -> Image {
    disabled_image_for(icon, dark_face())
}

/// The disabled variant for a light or dark face.
pub fn disabled_image_for(icon: Icon, dark: bool) -> Image {
    let images = if dark {
        DARK_DISABLED_IMAGES.get_or_init(|| {
            Icon::ALL
                .iter()
                .copied()
                .map(|i| render_disabled(i, true))
                .collect()
        })
    } else {
        DISABLED_IMAGES.get_or_init(|| {
            Icon::ALL
                .iter()
                .copied()
                .map(|i| render_disabled(i, false))
                .collect()
        })
    };
    images[icon.index()].clone()
}

/// An `ImageList` holding every icon in [`Icon::ALL`] order, ready for toolbars,
/// menus, trees and lists.
pub fn image_list() -> ImageList {
    image_list_for(dark_face())
}

/// An `ImageList` with the light or dark-face icon variant.
pub fn image_list_for(dark: bool) -> ImageList {
    let mut list = ImageList::new(16, 16);
    for &icon in Icon::ALL {
        list.add(&image_for(icon, dark));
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
                | b'J'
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
        let footprint_image = image(Icon::Walkability);
        let footprint = footprint_image.rgba();
        assert!(
            footprint
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] != 0 && pixel[1] > pixel[0].saturating_add(40)),
            "Walkability icon is a green footprint"
        );
        assert!(
            !footprint
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] != 0
                    && pixel[0] > pixel[1].saturating_add(40)
                    && pixel[0] > pixel[2].saturating_add(40)),
            "Walkability icon no longer has the old webcam's red lens"
        );
    }
}
