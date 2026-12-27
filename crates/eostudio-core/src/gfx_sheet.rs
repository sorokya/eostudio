//! Frame grids for sheet graphics (fb5-sheets).
//!
//! A "sheet" entry in a graphics library expands into the individual frames the
//! 0.3.29K client draws. Some kinds are one frame per EGF bitmap (NPC and
//! paperdoll entries; `Gfx_mapnpcs.cpp:68-155`, `Sys_players.cpp:542-566`),
//! while others pack several frames into one bitmap and the client slices it
//! with a fixed crop helper:
//!
//! - Character bodies (`gfx008` resources 101-109) are action sheets of skin
//!   rows and gender/facing frames (`Gfx_global_sprites.cpp:115-274`).
//! - Spell effects (`gfx024` layers) are horizontal animation strips split by
//!   the magic-mapper frame count (`Gfx_effect.cpp:39-62,72-110`).
//! - Spell icons (`gfx025`) are two 34x32 frames side by side
//!   (`Gfx_icon.cpp:32-43`).
//! - Map ground tiles and walls are quarter-width animation strips when wider
//!   than 250 / 120 pixels (`Gfx_tile.cpp:33-70`, `Gfx_wall.cpp:33-70`).
//!
//! Frame rectangles always match the client's crop formulas. Rebuilding a
//! resource starts from the original bitmap (preserving any uncovered padding
//! rows the client never crops, such as the 2 px below `gfx008` Ranged Attack)
//! and writes every sliced frame back at its rectangle, so slicing and
//! rebuilding an unmodified sheet is pixel-identical.

use crate::gfx_lib::{self, LibraryLayout, SheetKind};
use eostudio_egf::bitmap::Rgba8Image;

/// A pixel rectangle in one resource bitmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SheetRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl SheetRect {
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(self) -> u32 {
        self.x.saturating_add(self.width)
    }

    pub const fn bottom(self) -> u32 {
        self.y.saturating_add(self.height)
    }

    /// Whether `self` fits inside a `width` × `height` bitmap.
    pub const fn fits(self, width: u32, height: u32) -> bool {
        self.width > 0
            && self.height > 0
            && self.x.saturating_add(self.width) <= width
            && self.y.saturating_add(self.height) <= height
    }

    pub const fn contains(self, x: u32, y: u32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
}

/// Body action sheet names (`gfx008` resources 101-109).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BodyAction {
    Stand,
    Walk,
    Attack,
    Cast,
    ChairSit,
    FloorSit,
    Ranged,
    Face,
    Kind,
}

impl BodyAction {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Stand => "Stand",
            Self::Walk => "Walk",
            Self::Attack => "Attack",
            Self::Cast => "Cast",
            Self::ChairSit => "Sit Chair",
            Self::FloorSit => "Sit Floor",
            Self::Ranged => "Ranged Attack",
            Self::Face => "Face Strip",
            Self::Kind => "Kind",
        }
    }

    pub const fn resource_id(self) -> u32 {
        match self {
            Self::Stand => 101,
            Self::Walk => 102,
            Self::Attack => 103,
            Self::Cast => 104,
            Self::ChairSit => 105,
            Self::FloorSit => 106,
            Self::Ranged => 107,
            Self::Face => 108,
            Self::Kind => 109,
        }
    }
}

/// What a frame represents in the client, used for captions and the in-game
/// animation preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetRole {
    /// NPC logical sheet frame (`40*graphic+61` resource offsets 0..=39).
    Npc { offset: u32, front: bool, slot: u8 },
    /// Paperdoll layer frame resource offset (hair/equipment).
    Paperdoll { kind: SheetKind, offset: u32 },
    /// Character-body crop (`gfx008`).
    Body {
        action: BodyAction,
        skin: u32,
        gender: u8,
        facing: u8,
        frame: u8,
    },
    /// Spell-effect layer strip frame.
    Effect { layer: u8, frame: u32 },
    /// Two-frame `gfx025` spell icon sheet.
    SpellIcon { frame: u32 },
    /// `gfx023` map item pair.
    MapItem { icon: bool },
    /// Animated/single map tile or wall strip frame.
    MapStrip { frame: u32 },
    /// Anything without a client-specific role.
    Generic,
}

/// One editable frame cell of a sheet entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetFrame {
    pub resource: u32,
    /// Frame rectangle inside `resource`.
    pub rect: SheetRect,
    /// Short, plain-language role caption (for example `Walk Down 1`).
    pub caption: String,
    /// Client role/preview metadata.
    pub role: SheetRole,
    /// Index into the complete [`ResourceSliceLayout::frames`] of `resource`.
    pub slice: usize,
}

/// How one resource bitmap is divided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliceKind {
    /// The whole bitmap is one frame.
    Whole,
    /// `gfx008` action sheet crops.
    BodyGrid,
    /// Horizontal animation strip.
    Strip,
    /// Horizontal strip that can be one static bitmap.
    StaticOrStrip,
}

/// Complete client-defined slice layout of one resource bitmap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceSliceLayout {
    pub resource: u32,
    pub width: u32,
    pub height: u32,
    pub kind: SliceKind,
    pub frames: Vec<SheetFrame>,
}

/// Magic-mapper frame counts for effect ids `0..=33`
/// (`Sys_magicmap.cpp:119-169`; `docs/rendering/effects.md` §3.2).
pub const fn effect_frame_count(effect_id: u8) -> Option<u32> {
    let frames = match effect_id {
        0 => 4,
        1 => 4,
        2 => 8,
        3 => 8,
        4 => 7,
        5 => 5,
        6 => 4,
        7 => 4,
        8 => 6,
        9 => 5,
        10 => 4,
        11 => 4,
        12 => 4,
        13 => 6,
        14 => 6,
        15 => 4,
        16 => 7,
        17 => 7,
        18 => 4,
        19 => 5,
        20 => 7,
        21 => 5,
        22 => 6,
        23 => 5,
        24 => 4,
        25 => 5,
        26 => 5,
        27 => 4,
        28 => 5,
        29 => 6,
        30 => 15,
        31 => 6,
        32 => 4,
        33 => 5,
        _ => return None,
    };
    Some(frames)
}

fn npc_role(offset: u32) -> Option<(bool, u8, &'static str)> {
    // Resource offsets from `R = 40*g + 61` (`K/Gfx_mapnpcs.cpp:68-155`;
    // `docs/rendering/actors.md` §1.1). `front` is the Down-facing sheet;
    // back is Left-facing (Up/Right reuse them mirrored).
    Some(match offset {
        0 => (true, 0, "Stand Down"),
        1 => (true, 1, "Idle Down"),
        2 => (false, 0, "Stand Left"),
        3 => (false, 1, "Idle Left"),
        4 => (true, 2, "Walk Down 1"),
        5 => (true, 2, "Walk Down 2"),
        6 => (true, 2, "Walk Down 3"),
        7 => (true, 2, "Walk Down 4"),
        8 => (false, 2, "Walk Left 1"),
        9 => (false, 2, "Walk Left 2"),
        10 => (false, 2, "Walk Left 3"),
        11 => (false, 2, "Walk Left 4"),
        12 => (true, 6, "Attack Down 1"),
        13 => (true, 7, "Attack Down 2"),
        14 => (false, 6, "Attack Left 1"),
        15 => (false, 7, "Attack Left 2"),
        16 => (true, 8, "Alt Attack Down"),
        17 => (false, 8, "Alt Attack Left"),
        _ => return None,
    })
}

fn paperdoll_caption(kind: SheetKind, offset: u32) -> String {
    match kind {
        SheetKind::Hair => {
            let colour = offset / 4 + 1;
            match offset % 4 {
                0 => format!("Colour {colour} Front Base"),
                1 => format!("Colour {colour} Front Top"),
                2 => format!("Colour {colour} Back Base"),
                _ => format!("Colour {colour} Back Top"),
            }
        }
        SheetKind::Hat => match offset {
            0 => "Front".to_owned(),
            1 => "Middle".to_owned(),
            2 => "Back".to_owned(),
            _ => format!("Frame {}", offset + 1),
        },
        SheetKind::Boots => match offset {
            0 => "Stand Down".to_owned(),
            1 => "Stand Left".to_owned(),
            2..=5 => format!("Walk Down {}", offset - 1),
            6..=9 => format!("Walk Left {}", offset - 5),
            10 => "Attack Down 2".to_owned(),
            11 => "Attack Left 2".to_owned(),
            12 => "Sit Chair Down".to_owned(),
            13 => "Sit Chair Left".to_owned(),
            14 => "Sit Floor Down".to_owned(),
            15 => "Sit Floor Left".to_owned(),
            _ => format!("Frame {}", offset + 1),
        },
        SheetKind::Armor | SheetKind::Weapon | SheetKind::Shield => match offset {
            0 => "Stand Down".to_owned(),
            1 => "Stand Left".to_owned(),
            2..=5 => format!("Walk Down {}", offset - 1),
            6..=9 => format!("Walk Left {}", offset - 5),
            10 => "Cast Down".to_owned(),
            11 => "Cast Left".to_owned(),
            12 => "Attack Down 1".to_owned(),
            13 => "Attack Down 2".to_owned(),
            14 => "Attack Left 1".to_owned(),
            15 => "Attack Left 2".to_owned(),
            16 if kind == SheetKind::Armor => "Sit Chair Down".to_owned(),
            17 if kind == SheetKind::Armor => "Sit Chair Left".to_owned(),
            18 if kind == SheetKind::Armor => "Sit Floor Down".to_owned(),
            19 if kind == SheetKind::Armor => "Sit Floor Left".to_owned(),
            20 if kind == SheetKind::Armor => "Ranged Attack Down".to_owned(),
            21 if kind == SheetKind::Armor => "Ranged Attack Left".to_owned(),
            16 if kind == SheetKind::Weapon => "Attack Down 2 (top)".to_owned(),
            17 if kind == SheetKind::Weapon => "Ranged Attack Down".to_owned(),
            18 if kind == SheetKind::Weapon => "Ranged Attack Left".to_owned(),
            _ => format!("Frame {}", offset + 1),
        },
        _ => format!("Frame {}", offset + 1),
    }
}

fn push_frame(
    frames: &mut Vec<SheetFrame>,
    resource: u32,
    rect: SheetRect,
    caption: String,
    role: SheetRole,
) {
    let slice = frames.len();
    frames.push(SheetFrame {
        resource,
        rect,
        caption,
        role,
        slice,
    });
}

fn body_label(action: BodyAction, gender: u8, facing: u8, frame: u8) -> String {
    let gender = if gender == 0 { "Female" } else { "Male" };
    let facing = if facing == 0 { "Down" } else { "Left" };
    match action {
        BodyAction::Stand
        | BodyAction::Cast
        | BodyAction::ChairSit
        | BodyAction::FloorSit
        | BodyAction::Ranged => format!("{} {gender} {facing}", action.label()),
        BodyAction::Walk | BodyAction::Attack | BodyAction::Kind => {
            format!("{} {gender} {facing} {}", action.label(), frame + 1)
        }
        BodyAction::Face => format!("{} {gender}", action.label()),
    }
}

fn body_slice_layout(
    resource: u32,
    width: u32,
    height: u32,
    action: BodyAction,
) -> ResourceSliceLayout {
    let mut frames = Vec::new();
    match action {
        BodyAction::Face => {
            // `GetFaceStripRect`: 143x14 per skin row; the older client uses
            // 98*gender (7 rows), 0.3.29K 168*gender (12 rows)
            // (`Gfx_global_sprites.cpp:250-258`, old `Gfx_sprites.cpp:250-258`).
            let skins = height / 28;
            if width >= 143 && skins > 0 {
                for gender in 0..2u8 {
                    for skin in 0..skins {
                        let y = (height / 2) * u32::from(gender) + 14 * skin;
                        let rect = SheetRect::new(0, y, 143, 14);
                        if !rect.fits(width, height) {
                            continue;
                        }
                        push_frame(
                            &mut frames,
                            resource,
                            rect,
                            body_label(action, gender, 0, 0),
                            SheetRole::Body {
                                action,
                                skin,
                                gender,
                                facing: 0,
                                frame: 0,
                            },
                        );
                    }
                }
            }
        }
        BodyAction::Kind => {
            // `GetKindFrameRect`: 4 columns of 24x43, three skin rows
            // (`Gfx_global_sprites.cpp:260-274`).
            for row in 0..3u32 {
                for col in 0..4u32 {
                    let rect = SheetRect::new(24 * col, 43 * row, 24, 43);
                    if !rect.fits(width, height) {
                        continue;
                    }
                    let skin = match row {
                        0 => 8,
                        1 => 9,
                        _ => 11,
                    };
                    push_frame(
                        &mut frames,
                        resource,
                        rect,
                        format!("Kind Skin {skin} {}", col + 1),
                        SheetRole::Body {
                            action,
                            skin,
                            gender: 0,
                            facing: 0,
                            frame: col as u8,
                        },
                    );
                }
            }
        }
        _ => {
            let (cell_w, cell_h, facings, steps): (u32, u32, u32, u32) = match action {
                BodyAction::Stand => (18, 58, 2, 1),
                BodyAction::Walk => (26, 61, 2, 4),
                BodyAction::Attack => (24, 58, 2, 2),
                BodyAction::Cast => (18, 62, 2, 1),
                BodyAction::ChairSit => (24, 52, 2, 1),
                BodyAction::FloorSit => (24, 43, 2, 1),
                BodyAction::Ranged => (25, 58, 2, 1),
                BodyAction::Face | BodyAction::Kind => unreachable!(),
            };
            // `gfx008` resources hold `skins` rows (12 in 0.3.29K, 7 in the
            // 0.0.28 art; `docs/rendering/actors.md` §2.2).
            let skins = height / cell_h;
            if skins == 0 || cell_w == 0 {
                return ResourceSliceLayout {
                    resource,
                    width,
                    height,
                    kind: SliceKind::BodyGrid,
                    frames,
                };
            }
            for gender in 0..2u8 {
                let gender_w = match action {
                    BodyAction::Stand | BodyAction::Cast => 36,
                    BodyAction::Walk => 208,
                    BodyAction::Attack => 96,
                    BodyAction::ChairSit | BodyAction::FloorSit => 48,
                    BodyAction::Ranged => 50,
                    _ => 0,
                };
                for facing in 0..facings as u8 {
                    let facing_w = match action {
                        BodyAction::Stand | BodyAction::Cast => 18,
                        BodyAction::Walk => 104,
                        BodyAction::Attack => 48,
                        BodyAction::ChairSit | BodyAction::FloorSit => 24,
                        BodyAction::Ranged => 25,
                        _ => 0,
                    };
                    for skin in 0..skins {
                        for step in 0..steps as u8 {
                            let step_w = match action {
                                BodyAction::Walk | BodyAction::Attack => cell_w * u32::from(step),
                                _ => 0,
                            };
                            let x = gender_w * u32::from(gender)
                                + facing_w * u32::from(facing)
                                + step_w;
                            let y = cell_h * skin;
                            let rect = SheetRect::new(x, y, cell_w, cell_h);
                            if !rect.fits(width, height) {
                                continue;
                            }
                            let frame = if steps > 1 { step } else { 0 };
                            push_frame(
                                &mut frames,
                                resource,
                                rect,
                                body_label(action, gender, facing, frame),
                                SheetRole::Body {
                                    action,
                                    skin,
                                    gender,
                                    facing,
                                    frame,
                                },
                            );
                        }
                    }
                }
            }
        }
    }
    ResourceSliceLayout {
        resource,
        width,
        height,
        kind: SliceKind::BodyGrid,
        frames,
    }
}

fn strip_layout(
    resource: u32,
    width: u32,
    height: u32,
    count: u32,
    kind: SliceKind,
    layer_name: Option<&str>,
    role: impl Fn(u32, &str) -> (String, SheetRole),
) -> ResourceSliceLayout {
    let mut frames = Vec::new();
    let name = layer_name.unwrap_or("");
    if count <= 1 || width == 0 || height == 0 {
        let role = role(0, name);
        push_frame(
            &mut frames,
            resource,
            SheetRect::new(0, 0, width, height),
            role.0,
            role.1,
        );
    } else {
        // Client formulas use integer division; any remainder columns stay
        // outside every frame and are preserved by the original base image.
        let frame_w = width / count;
        if frame_w > 0 {
            for frame in 0..count {
                let rect = SheetRect::new(frame_w * frame, 0, frame_w, height);
                let (caption, frame_role) = role(frame, name);
                push_frame(&mut frames, resource, rect, caption, frame_role);
            }
        }
    }
    ResourceSliceLayout {
        resource,
        width,
        height,
        kind,
        frames,
    }
}

/// Builds the complete client-defined slice layout for one stored resource.
///
/// `entry_id` is the sheet entry's graphic id (used for effect frame counts).
pub fn resource_layout(
    file: &str,
    entry_id: u32,
    resource: u32,
    width: u32,
    height: u32,
) -> ResourceSliceLayout {
    let info = gfx_lib::library_info(file);
    let layout = info.as_ref().map(|info| info.layout);
    match layout {
        Some(LibraryLayout::CharacterBodies) => {
            let action = match resource {
                101 => Some(BodyAction::Stand),
                102 => Some(BodyAction::Walk),
                103 => Some(BodyAction::Attack),
                104 => Some(BodyAction::Cast),
                105 => Some(BodyAction::ChairSit),
                106 => Some(BodyAction::FloorSit),
                107 => Some(BodyAction::Ranged),
                108 => Some(BodyAction::Face),
                109 => Some(BodyAction::Kind),
                _ => None,
            };
            match action {
                Some(action) => body_slice_layout(resource, width, height, action),
                None => whole_layout(resource, width, height, SheetRole::Generic, "Bitmap"),
            }
        }
        Some(LibraryLayout::Sheets(SheetKind::Effect)) => {
            let effect_id = u8::try_from(entry_id.saturating_sub(1)).ok();
            let count = effect_id.and_then(effect_frame_count).unwrap_or(1);
            let layer = ((resource.saturating_sub(101)) % 3) as u8;
            let layer_name = match layer {
                0 => "Base",
                1 => "Blend",
                _ => "Solid",
            };
            let _ = layer;
            strip_layout(
                resource,
                width,
                height,
                count,
                SliceKind::Strip,
                Some(layer_name),
                |frame, layer| {
                    let caption = if count <= 1 {
                        layer.to_owned()
                    } else {
                        format!("{layer} {}", frame + 1)
                    };
                    (
                        caption,
                        SheetRole::Effect {
                            layer: match layer {
                                "Base" => 0,
                                "Blend" => 1,
                                _ => 2,
                            },
                            frame,
                        },
                    )
                },
            )
        }
        Some(LibraryLayout::OffsetResources { .. }) => {
            // `GetIconRect` (`Gfx_icon.cpp:32-43`): two 34x32 frames.
            if width == 68 && height == 32 {
                let mut frames = Vec::new();
                for frame in 0..2u32 {
                    push_frame(
                        &mut frames,
                        resource,
                        SheetRect::new(34 * frame, 0, 34, 32),
                        if frame == 0 { "Normal" } else { "Highlighted" }.to_owned(),
                        SheetRole::SpellIcon { frame },
                    );
                }
                ResourceSliceLayout {
                    resource,
                    width,
                    height,
                    kind: SliceKind::Strip,
                    frames,
                }
            } else {
                whole_layout(
                    resource,
                    width,
                    height,
                    SheetRole::SpellIcon { frame: 0 },
                    "Icon",
                )
            }
        }
        Some(LibraryLayout::Sheets(kind @ SheetKind::Npc)) => {
            let base = gfx_lib::entry_resources(file, entry_id)
                .into_iter()
                .next()
                .unwrap_or(resource);
            let offset = resource.saturating_sub(base);
            let _ = kind;
            if let Some((front, slot, caption)) = npc_role(offset) {
                whole_layout_with_role(
                    resource,
                    width,
                    height,
                    SheetRole::Npc {
                        offset,
                        front,
                        slot,
                    },
                    caption,
                )
            } else {
                whole_layout(
                    resource,
                    width,
                    height,
                    SheetRole::Generic,
                    &format!("Frame {}", offset + 1),
                )
            }
        }
        Some(LibraryLayout::Sheets(kind @ SheetKind::MapItem)) => {
            let base = gfx_lib::entry_resources(file, entry_id)
                .into_iter()
                .next()
                .unwrap_or(resource);
            let offset = resource.saturating_sub(base);
            let icon = offset % 2 == 1;
            match (kind, icon) {
                (SheetKind::MapItem, false) => whole_layout(
                    resource,
                    width,
                    height,
                    SheetRole::MapItem { icon: false },
                    "Ground",
                ),
                (SheetKind::MapItem, true) => whole_layout(
                    resource,
                    width,
                    height,
                    SheetRole::MapItem { icon: true },
                    "Inventory Icon",
                ),
                _ => whole_layout(resource, width, height, SheetRole::Generic, "Bitmap"),
            }
        }
        Some(LibraryLayout::Sheets(kind))
            if matches!(
                kind,
                SheetKind::Hair
                    | SheetKind::Boots
                    | SheetKind::Armor
                    | SheetKind::Hat
                    | SheetKind::Weapon
                    | SheetKind::Shield
            ) =>
        {
            let base = gfx_lib::entry_resources(file, entry_id)
                .into_iter()
                .next()
                .unwrap_or(resource);
            let offset = resource.saturating_sub(base);
            whole_layout_with_role(
                resource,
                width,
                height,
                SheetRole::Paperdoll { kind, offset },
                &paperdoll_caption(kind, offset),
            )
        }
        Some(LibraryLayout::Resources) => {
            // Map tiles (`gfx003`) and walls (`gfx006`) split into four frames
            // when wider than the client threshold (`Gfx_tile.cpp:33-70`,
            // `Gfx_wall.cpp:33-70`). Other resource libraries are single
            // bitmaps.
            match gfx_lib::library_number(file) {
                Some(3) if width > 250 => strip_layout(
                    resource,
                    width,
                    height,
                    4,
                    SliceKind::StaticOrStrip,
                    None,
                    |frame, _| (format!("Tile {}", frame + 1), SheetRole::MapStrip { frame }),
                ),
                Some(6) if width > 120 => strip_layout(
                    resource,
                    width,
                    height,
                    4,
                    SliceKind::StaticOrStrip,
                    None,
                    |frame, _| (format!("Wall {}", frame + 1), SheetRole::MapStrip { frame }),
                ),
                Some(3) => whole_layout_with_role(
                    resource,
                    width,
                    height,
                    SheetRole::MapStrip { frame: 0 },
                    "Tile",
                ),
                Some(6) => whole_layout_with_role(
                    resource,
                    width,
                    height,
                    SheetRole::MapStrip { frame: 0 },
                    "Wall",
                ),
                _ => whole_layout(resource, width, height, SheetRole::Generic, "Bitmap"),
            }
        }
        Some(LibraryLayout::Sheets(_)) => {
            whole_layout(resource, width, height, SheetRole::Generic, "Bitmap")
        }
        None => whole_layout(resource, width, height, SheetRole::Generic, "Bitmap"),
    }
}

fn whole_layout(
    resource: u32,
    width: u32,
    height: u32,
    role: SheetRole,
    caption: &str,
) -> ResourceSliceLayout {
    whole_layout_with_role(resource, width, height, role, caption)
}

fn whole_layout_with_role(
    resource: u32,
    width: u32,
    height: u32,
    role: SheetRole,
    caption: &str,
) -> ResourceSliceLayout {
    let mut frames = Vec::new();
    push_frame(
        &mut frames,
        resource,
        SheetRect::new(0, 0, width, height),
        caption.to_owned(),
        role,
    );
    ResourceSliceLayout {
        resource,
        width,
        height,
        kind: SliceKind::Whole,
        frames,
    }
}

/// Expands one library entry into the frame grid for its sheet document.
///
/// `stored_resources` is every resource id stored in the library;
/// `sizes(resource)` returns its pixel dimensions (or `None` when unreadable).
/// Character-body entries are skins, so only cells belonging to that skin are
/// returned; every other kind returns all of the entry's present frames.
pub fn sheet_frames(
    file: &str,
    entry_id: u32,
    stored_resources: &[u32],
    sizes: &impl Fn(u32) -> Option<(u32, u32)>,
) -> Vec<SheetFrame> {
    let mut resources: Vec<u32> = stored_resources.to_vec();
    resources.sort_unstable();
    resources.dedup();
    let mut frames = Vec::new();
    let layout = gfx_lib::library_info(file).map(|info| info.layout);
    if layout == Some(LibraryLayout::CharacterBodies) {
        let body_resources: Vec<u32> = gfx_lib::BODY_SHEETS
            .iter()
            .copied()
            .filter(|resource| resources.contains(resource))
            .collect();
        for resource in body_resources {
            let Some((width, height)) = sizes(resource) else {
                continue;
            };
            let layout = resource_layout(file, entry_id, resource, width, height);
            for frame in layout.frames {
                if matches!(frame.role, SheetRole::Body { skin, .. } if skin == entry_id) {
                    frames.push(frame);
                }
            }
        }
        return frames;
    }
    for resource in resources {
        if gfx_lib::entry_id_for_resource(file, resource) != Some(entry_id) {
            continue;
        }
        let Some((width, height)) = sizes(resource) else {
            continue;
        };
        if width == 0 || height == 0 {
            continue;
        }
        let layout = resource_layout(file, entry_id, resource, width, height);
        frames.extend(
            layout
                .frames
                .into_iter()
                .filter(|frame| frame.rect.width > 0 && frame.rect.height > 0),
        );
    }
    frames
}

/// The complete bitmap layout a new sheet entry needs, derived from an
/// existing entry of the same library (its template): one row of frames per
/// resource, keeping the kind's client frame sizes and resource offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetTemplate {
    /// Frames in row-major order across the entry's resources.
    pub frames: Vec<SheetFrame>,
    /// Each bitmap to create: `(resource id, width, height)`, ascending by
    /// resource id.
    pub resources: Vec<(u32, u32, u32)>,
    /// The common frame cell size when every frame has the same size.
    pub frame_size: Option<(u32, u32)>,
}

/// Builds the expected frame and resource layout for a new entry `new_id`
/// from an existing `template_id` in the same library.
///
/// `stored_resources` is every resource id stored in the library and
/// `sizes(resource)` returns a bitmap's pixel size. Effect strips adjust
/// their frame count for `new_id` (`effect_frame_count`); other sheet kinds
/// keep the template's one-frame-per-resource sizes.
pub fn sheet_template(
    file: &str,
    template_id: u32,
    new_id: u32,
    stored_resources: &[u32],
    sizes: &impl Fn(u32) -> Option<(u32, u32)>,
) -> Option<SheetTemplate> {
    let layout = gfx_lib::library_info(file)?.layout;
    let LibraryLayout::Sheets(kind) = layout else {
        return None;
    };
    let template_base = *gfx_lib::entry_resources(file, template_id).first()?;
    let new_base = *gfx_lib::entry_resources(file, new_id).first()?;
    let template_frames = sheet_frames(file, template_id, stored_resources, sizes);
    if template_frames.is_empty() {
        return None;
    }
    // One template sample per resource offset; sheet_frames groups resources
    // in ascending resource order.
    let mut samples: std::collections::BTreeMap<u32, SheetFrame> =
        std::collections::BTreeMap::new();
    for frame in template_frames {
        let Some(offset) = frame.resource.checked_sub(template_base) else {
            continue;
        };
        samples.entry(offset).or_insert(frame);
    }
    if samples.is_empty() {
        return None;
    }
    let effect_frames = if kind == SheetKind::Effect {
        let effect_id = u8::try_from(new_id.saturating_sub(1)).ok()?;
        Some(effect_frame_count(effect_id).unwrap_or(1).max(1))
    } else {
        None
    };
    let mut frames = Vec::new();
    let mut resources = Vec::new();
    for (offset, sample) in samples {
        let Some(template_dims) = sizes(sample.resource) else {
            continue;
        };
        let Some(new_resource) = new_base.checked_add(offset) else {
            continue;
        };
        if let Some(count) = effect_frames {
            let cell_w = sample.rect.width.max(1);
            let cell_h = sample.rect.height.max(1);
            let new_w = cell_w.checked_mul(count)?;
            let new_h = cell_h;
            let layout = resource_layout(file, new_id, new_resource, new_w, new_h);
            for mut frame in layout.frames {
                frame.resource = new_resource;
                frame.slice = frames.len();
                frames.push(frame);
            }
            resources.push((new_resource, new_w, new_h));
        } else {
            let mut frame = sample;
            frame.resource = new_resource;
            frame.slice = frames.len();
            frames.push(frame);
            resources.push((new_resource, template_dims.0, template_dims.1));
        }
    }
    if frames.is_empty() {
        return None;
    }
    let first = (frames[0].rect.width, frames[0].rect.height);
    let frame_size = frames
        .iter()
        .all(|frame| (frame.rect.width, frame.rect.height) == first)
        .then_some(first);
    resources.sort_unstable_by_key(|(resource, _, _)| *resource);
    Some(SheetTemplate {
        frames,
        resources,
        frame_size,
    })
}

/// Resizes every frame cell of a sheet template to `width` × `height`.
///
/// The resource slots, roles and captions stay the same. A resource holding
/// one frame becomes `width` × `height`; a horizontal strip becomes
/// `width * frames` × `height` with its frames laid out left to right.
pub fn resize_template(template: &SheetTemplate, width: u32, height: u32) -> SheetTemplate {
    let width = width.max(1);
    let height = height.max(1);
    let mut by_resource: std::collections::BTreeMap<u32, Vec<usize>> =
        std::collections::BTreeMap::new();
    for (index, frame) in template.frames.iter().enumerate() {
        by_resource.entry(frame.resource).or_default().push(index);
    }
    let mut frames = template.frames.clone();
    let mut resources: Vec<(u32, u32, u32)> = template
        .resources
        .iter()
        .map(|(resource, _, _)| (*resource, width, height))
        .collect();
    for (resource, indices) in &by_resource {
        let single = indices.len() == 1;
        let first_rect = template.frames[indices[0]].rect;
        let horizontal = !single
            && indices.iter().enumerate().all(|(order, index)| {
                let rect = template.frames[*index].rect;
                rect.width == first_rect.width
                    && rect.height == first_rect.height
                    && rect.y == first_rect.y
                    && rect.x == first_rect.x + order as u32 * first_rect.width
            });
        if single {
            let frame = &mut frames[indices[0]];
            frame.rect = SheetRect::new(0, 0, width, height);
        } else if horizontal {
            for (order, index) in indices.iter().enumerate() {
                let frame = &mut frames[*index];
                frame.rect = SheetRect::new(order as u32 * width, 0, width, height);
            }
            if let Some(entry) = resources
                .iter_mut()
                .find(|(candidate, _, _)| candidate == resource)
            {
                entry.1 = width.saturating_mul(indices.len() as u32);
                entry.2 = height;
            }
        } else {
            // Grid layouts (character bodies) keep their original resource
            // dimensions; only their frame rectangles are scaled individually.
            for index in indices {
                let frame = &mut frames[*index];
                let old = template.frames[*index].rect;
                frame.rect = SheetRect::new(old.x, old.y, width, height);
            }
        }
    }
    for (slice, frame) in frames.iter_mut().enumerate() {
        frame.slice = slice;
    }
    let first = frames
        .first()
        .map(|frame| (frame.rect.width, frame.rect.height));
    let frame_size = first.filter(|size| {
        frames
            .iter()
            .all(|frame| (frame.rect.width, frame.rect.height) == *size)
    });
    resources.sort_unstable_by_key(|(resource, _, _)| *resource);
    SheetTemplate {
        frames,
        resources,
        frame_size,
    }
}

/// Copies the pixels of `rect` out of `image`.
pub fn slice_image(image: &Rgba8Image, rect: SheetRect) -> Option<Rgba8Image> {
    if !rect.fits(image.width, image.height) {
        return None;
    }
    let mut pixels = Vec::with_capacity((rect.width * rect.height * 4) as usize);
    for y in 0..rect.height {
        let sy = rect.y + y;
        let start = ((sy * image.width + rect.x) * 4) as usize;
        let len = (rect.width * 4) as usize;
        let end = start.checked_add(len)?;
        pixels.extend_from_slice(image.pixels.get(start..end)?);
    }
    Some(Rgba8Image {
        width: rect.width,
        height: rect.height,
        pixels,
    })
}

/// Writes `src` into `dst` at `rect`, requiring matching dimensions and bounds.
pub fn paste_image(dst: &mut Rgba8Image, rect: SheetRect, src: &Rgba8Image) -> Result<(), String> {
    if src.width != rect.width || src.height != rect.height {
        return Err(format!(
            "Frame image is {}x{}, expected {}x{}.",
            src.width, src.height, rect.width, rect.height
        ));
    }
    if !rect.fits(dst.width, dst.height) {
        return Err("Frame rectangle lies outside the sheet bitmap.".to_owned());
    }
    for y in 0..rect.height {
        let src_start = (y * src.width * 4) as usize;
        let src_end = src_start + (src.width * 4) as usize;
        let dst_start = (((rect.y + y) * dst.width + rect.x) * 4) as usize;
        let dst_end = dst_start + (src.width * 4) as usize;
        let Some(src_slice) = src.pixels.get(src_start..src_end) else {
            return Err("Frame image data is truncated.".to_owned());
        };
        let Some(dst_slice) = dst.pixels.get_mut(dst_start..dst_end) else {
            return Err("Sheet bitmap data is truncated.".to_owned());
        };
        dst_slice.copy_from_slice(src_slice);
    }
    Ok(())
}

/// Slices every frame of `layout` from `image`, in layout order.
pub fn slice_frames(image: &Rgba8Image, layout: &ResourceSliceLayout) -> Option<Vec<Rgba8Image>> {
    if image.width != layout.width || image.height != layout.height {
        return None;
    }
    layout
        .frames
        .iter()
        .map(|frame| slice_image(image, frame.rect))
        .collect()
}

/// Rebuilds the resource bitmap deterministically from `frames`, preserving
/// any pixels outside the client's frames (for example unused padding rows).
pub fn rebuild_resource(
    original: &Rgba8Image,
    layout: &ResourceSliceLayout,
    frames: &[Rgba8Image],
) -> Result<Rgba8Image, String> {
    if frames.len() != layout.frames.len() {
        return Err(format!(
            "Sheet has {} frames but {} were supplied.",
            layout.frames.len(),
            frames.len()
        ));
    }
    let mut out = original.clone();
    for (frame_rect, frame_image) in layout.frames.iter().zip(frames.iter()) {
        paste_image(&mut out, frame_rect.rect, frame_image)?;
    }
    Ok(out)
}

/// Slices, optionally replaces some frames, and rebuilds the resource bitmap.
pub fn replace_resource_frame(
    original: &Rgba8Image,
    layout: &ResourceSliceLayout,
    slice: usize,
    replacement: &Rgba8Image,
) -> Result<Rgba8Image, String> {
    let mut frames = slice_frames(original, layout)
        .ok_or_else(|| "The sheet bitmap dimensions do not match its frame layout.".to_owned())?;
    let Some(frame) = frames.get_mut(slice) else {
        return Err(format!("Frame index {slice} is out of range."));
    };
    let rect = layout.frames[slice].rect;
    if replacement.width != rect.width || replacement.height != rect.height {
        return Err(format!(
            "Frame image is {}x{}, expected {}x{}.",
            replacement.width, replacement.height, rect.width, rect.height
        ));
    }
    *frame = replacement.clone();
    rebuild_resource(original, layout, &frames)
}

/// A blank (transparent-key) frame image of `rect`'s dimensions.
pub fn blank_frame(rect: SheetRect, fill: [u8; 4]) -> Rgba8Image {
    Rgba8Image {
        width: rect.width,
        height: rect.height,
        pixels: fill.repeat((rect.width * rect.height) as usize),
    }
}

/// How a mismatched image is fitted to a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameFit {
    /// Nearest-neighbour scale to the frame size.
    Scale,
    /// Centre-crop (or pad transparent) to the frame size.
    Crop,
    /// Place at the top-left and fill the rest transparent.
    Pad,
}

/// Fits `src` into a `width` × `height` image using `fit`.
pub fn fit_image(src: &Rgba8Image, width: u32, height: u32, fit: FrameFit) -> Rgba8Image {
    if width == 0 || height == 0 {
        return Rgba8Image {
            width,
            height,
            pixels: Vec::new(),
        };
    }
    if src.width == width && src.height == height {
        return src.clone();
    }
    match fit {
        FrameFit::Scale => {
            let mut pixels = Vec::with_capacity((width * height * 4) as usize);
            for y in 0..height {
                let sy = ((u64::from(y) * u64::from(src.height)) / u64::from(height))
                    .min(u64::from(src.height.saturating_sub(1))) as u32;
                for x in 0..width {
                    let sx = ((u64::from(x) * u64::from(src.width)) / u64::from(width))
                        .min(u64::from(src.width.saturating_sub(1)))
                        as u32;
                    if src.width == 0 || src.height == 0 {
                        pixels.extend_from_slice(&[0, 0, 0, 0]);
                        continue;
                    }
                    let at = ((sy * src.width + sx) * 4) as usize;
                    match src.pixels.get(at..at + 4) {
                        Some(pixel) => pixels.extend_from_slice(pixel),
                        None => pixels.extend_from_slice(&[0, 0, 0, 0]),
                    }
                }
            }
            Rgba8Image {
                width,
                height,
                pixels,
            }
        }
        FrameFit::Crop => {
            let mut out = blank_frame(SheetRect::new(0, 0, width, height), [0, 0, 0, 0]);
            let src_x = src.width.saturating_sub(width) / 2;
            let src_y = src.height.saturating_sub(height) / 2;
            let dst_x = width.saturating_sub(src.width) / 2;
            let dst_y = height.saturating_sub(src.height) / 2;
            let copy_w = width.min(src.width);
            let copy_h = height.min(src.height);
            for y in 0..copy_h {
                let sy = src_y + y;
                let dst_start = (((dst_y + y) * width + dst_x) * 4) as usize;
                let src_start = ((sy * src.width + src_x) * 4) as usize;
                let len = (copy_w * 4) as usize;
                if let (Some(s), Some(d)) = (
                    src.pixels.get(src_start..src_start + len),
                    out.pixels.get_mut(dst_start..dst_start + len),
                ) {
                    d.copy_from_slice(s);
                }
            }
            out
        }
        FrameFit::Pad => {
            let mut out = blank_frame(SheetRect::new(0, 0, width, height), [0, 0, 0, 0]);
            let copy_w = width.min(src.width);
            let copy_h = height.min(src.height);
            for y in 0..copy_h {
                let dst_start = (y * width * 4) as usize;
                let src_start = (y * src.width * 4) as usize;
                let len = (copy_w * 4) as usize;
                if let (Some(s), Some(d)) = (
                    src.pixels.get(src_start..src_start + len),
                    out.pixels.get_mut(dst_start..dst_start + len),
                ) {
                    d.copy_from_slice(s);
                }
            }
            out
        }
    }
}

/// Splits a horizontal or vertical strip/grid image into `count` same-size
/// cells in row-major order.
pub fn split_strip(
    image: &Rgba8Image,
    frame_w: u32,
    frame_h: u32,
    count: usize,
) -> Option<Vec<Rgba8Image>> {
    if frame_w == 0 || frame_h == 0 || count == 0 || image.width == 0 || image.height == 0 {
        return None;
    }
    if !image.width.is_multiple_of(frame_w) || !image.height.is_multiple_of(frame_h) {
        return None;
    }
    let cols = (image.width / frame_w) as usize;
    let rows = (image.height / frame_h) as usize;
    if cols.checked_mul(rows)? != count {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for row in 0..rows {
        for col in 0..cols {
            let rect = SheetRect::new(col as u32 * frame_w, row as u32 * frame_h, frame_w, frame_h);
            out.push(slice_image(image, rect)?);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32) -> Rgba8Image {
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                pixels.extend_from_slice(&[
                    (x * 3 % 251) as u8,
                    (y * 5 % 251) as u8,
                    ((x + y) % 251) as u8,
                    255,
                ]);
            }
        }
        Rgba8Image {
            width,
            height,
            pixels,
        }
    }

    #[test]
    fn npc_captions_and_offsets_follow_the_client_frame_order() {
        assert_eq!(npc_role(4), Some((true, 2, "Walk Down 1")));
        assert_eq!(npc_role(15), Some((false, 7, "Attack Left 2")));
        let layout = resource_layout("gfx021", 1, 105, 23, 23);
        assert_eq!(layout.frames.len(), 1);
        assert_eq!(layout.frames[0].caption, "Walk Down 1");
    }

    #[test]
    fn sheet_template_maps_resources_and_effect_frame_counts() {
        let npc_ids: Vec<u32> = (101..=118).collect();
        let tpl =
            sheet_template("gfx021", 1, 2, &npc_ids, &|_| Some((23, 23))).expect("NPC template");
        assert_eq!(tpl.frame_size, Some((23, 23)));
        assert_eq!(tpl.frames.len(), 18);
        assert_eq!(tpl.resources.len(), 18);
        assert_eq!(tpl.resources[0], (141, 23, 23));
        assert_eq!(tpl.frames[0].resource, 141);
        assert_eq!(tpl.frames[0].caption, "Stand Down");

        // Effect strips keep the frame cell size but use the new entry's
        // magic-mapper frame count.
        let effect_ids: Vec<u32> = (101..=103).collect();
        let same = sheet_template("gfx024", 1, 2, &effect_ids, &|_| Some((400, 100)))
            .expect("effect template");
        assert_eq!(same.resources[0], (104, 400, 100));
        assert_eq!(same.frames.len(), 12);
        let single = sheet_template("gfx024", 1, 35, &effect_ids, &|_| Some((400, 100)))
            .expect("single-frame effect template");
        assert_eq!(single.resources[0], (203, 100, 100));
        assert_eq!(single.frames.len(), 3);
        assert_eq!(single.frame_size, Some((100, 100)));

        // Non-sheet libraries have no sheet template.
        assert!(sheet_template("gfx003", 101, 500, &[101], &|_| Some((64, 32))).is_none());
    }

    #[test]
    fn body_layout_slices_and_rebuilds_a_stand_sheet() {
        // 72x116 is the 0.3.29K 2-skin subset of the 72x696 StandSheet.
        let source = image(72, 116);
        let layout = resource_layout("gfx008", 0, 101, 72, 116);
        assert_eq!(layout.frames.len(), 8);
        let frames = slice_frames(&source, &layout).expect("slice");
        let rebuilt = rebuild_resource(&source, &layout, &frames).expect("rebuild");
        assert_eq!(rebuilt, source);
        assert!(
            frames
                .iter()
                .any(|frame| frame.width == 18 && frame.height == 58)
        );
    }

    #[test]
    fn effect_strip_slices_by_the_magic_mapper_frame_count() {
        let source = image(400, 100);
        let layout = resource_layout("gfx024", 1, 101, 400, 100);
        assert_eq!(layout.frames.len(), 4);
        assert_eq!(layout.frames[0].rect, SheetRect::new(0, 0, 100, 100));
        let frames = slice_frames(&source, &layout).expect("slice");
        let rebuilt = rebuild_resource(&source, &layout, &frames).expect("rebuild");
        assert_eq!(rebuilt, source);
    }

    #[test]
    fn spell_icons_are_two_thirty_four_by_thirty_two_frames() {
        let source = image(68, 32);
        let layout = resource_layout("gfx025", 5, 105, 68, 32);
        assert_eq!(layout.frames.len(), 2);
        assert_eq!(layout.frames[1].rect, SheetRect::new(34, 0, 34, 32));
        assert_eq!(layout.frames[1].caption, "Highlighted");
        let frames = slice_frames(&source, &layout).expect("slice");
        assert_eq!(rebuild_resource(&source, &layout, &frames).unwrap(), source);
    }

    #[test]
    fn frame_fit_modes_have_distinct_geometry() {
        let source = image(4, 4);
        let scaled = fit_image(&source, 8, 8, FrameFit::Scale);
        assert_eq!((scaled.width, scaled.height), (8, 8));
        let padded = fit_image(&source, 8, 8, FrameFit::Pad);
        assert_eq!(&padded.pixels[..4], &source.pixels[..4]);
        assert_eq!(&padded.pixels[((7) * 4) as usize..][..4], &[0, 0, 0, 0]);
        let cropped = fit_image(&source, 2, 2, FrameFit::Crop);
        assert_eq!((cropped.width, cropped.height), (2, 2));
        let split = split_strip(&image(8, 4), 4, 4, 2).expect("strip");
        assert_eq!(split.len(), 2);
    }

    #[test]
    fn out_of_range_replacement_errors_instead_of_panicking() {
        let source = image(68, 32);
        let layout = resource_layout("gfx025", 1, 101, 68, 32);
        let tiny = image(4, 4);
        assert!(replace_resource_frame(&source, &layout, 0, &tiny).is_err());
        assert!(replace_resource_frame(&source, &layout, 99, &tiny).is_err());
        assert!(slice_image(&source, SheetRect::new(60, 0, 34, 32)).is_none());
    }
}
