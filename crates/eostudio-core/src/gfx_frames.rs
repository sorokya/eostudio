//! Client meaning of every sheet frame: caption, tooltip hint, facing, pose
//! and whether the client draws it at all.
//!
//! This is the single table used by captions, the sheet previews, the Paint
//! game view and frame tooltips. The rules come from the 0.3.29K client:
//! `Sys_players.cpp:542-1540` (equipment layers), `Gfx_global_sprites.cpp:115-298`
//! (bodies and faces), `Gfx_mapnpcs.cpp:68-155` and `Gfx_global_npcs.cpp:50-188`
//! (NPCs), `Gfx_effect.cpp:39-62`, `Gfx_icon.cpp:32-43` and
//! `Gfx_mapitems.cpp:83,123` (`docs/rendering/actors.md` §1-2).

use crate::client_tables::defaults_03x_shared;
use crate::gfx_lib::SheetKind;
use crate::gfx_sheet::{BodyAction, SheetRole};

/// Which way the selected frame itself faces in the client art.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameFacing {
    Down,
    Left,
}

impl FrameFacing {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Down => "Down",
            Self::Left => "Left",
        }
    }

    pub const fn is_front(self) -> bool {
        matches!(self, Self::Down)
    }
}

/// The client action a frame belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameAction {
    Stand,
    Walk,
    Attack,
    Ranged,
    Cast,
    SitChair,
    SitFloor,
    AltAttack,
}

/// Which weapon the preview must wear so the client's pose really draws the
/// selected frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreviewWeapon {
    /// Any weapon (or none).
    Any,
    /// A melee (non-ranged) weapon.
    Melee,
    /// A ranged weapon (`IsRangedWeapon`).
    Ranged,
}

/// How the preview should present the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameMode {
    /// Pose an actor using `facing`, `action` and `step`.
    Actor,
    /// The client never draws this frame for this entry.
    Unused,
    /// Show the selected bitmap frame directly (face strip, unused frames).
    Picture,
    Effect {
        frame: u32,
    },
    SpellIcon {
        highlighted: bool,
    },
    MapItemGround,
    MapItemIcon,
}

/// One frame's client meaning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameInfo {
    pub caption: String,
    /// Short plain-language note for the frame tooltip (at most 80 characters).
    pub hint: String,
    pub facing: Option<FrameFacing>,
    pub action: FrameAction,
    pub step: u8,
    pub used: bool,
    pub weapon: PreviewWeapon,
    pub mode: FrameMode,
}

impl FrameInfo {
    fn unused() -> Self {
        Self {
            caption: "Not used by the game".to_owned(),
            hint: "The client never draws this frame".to_owned(),
            facing: None,
            action: FrameAction::Stand,
            step: 0,
            used: false,
            weapon: PreviewWeapon::Any,
            mode: FrameMode::Unused,
        }
    }

    fn unused_facing(facing: FrameFacing) -> Self {
        let mut info = Self::unused();
        info.facing = Some(facing);
        info
    }

    fn actor(
        caption: impl Into<String>,
        facing: FrameFacing,
        action: FrameAction,
        step: u8,
    ) -> Self {
        Self {
            caption: caption.into(),
            hint: String::new(),
            facing: Some(facing),
            action,
            step,
            used: true,
            weapon: PreviewWeapon::Any,
            mode: FrameMode::Actor,
        }
    }

    fn with_hint(mut self, hint: &str) -> Self {
        debug_assert!(hint.chars().count() <= 80, "tooltip hint too long: {hint}");
        self.hint = hint.to_owned();
        self
    }

    fn with_weapon(mut self, weapon: PreviewWeapon) -> Self {
        self.weapon = weapon;
        self
    }
}

/// `IsRangedWeapon` doll graphics (`K/Sys_weaponmap.h:8-19`,
/// `K/Sys_weaponmap.cpp:57-65`).
pub const fn is_ranged_weapon_graphic(id: u32) -> bool {
    matches!(id, 42 | 43 | 49 | 50 | 58 | 73)
}

/// Back-worn shield graphics (`K/Sys_players.cpp:582-586`).
pub const fn is_back_shield_graphic(id: u32) -> bool {
    matches!(id, 10 | 11 | 14 | 15 | 16 | 18 | 19)
}

/// The client meaning of a paperdoll layer frame (hair, boots, armor, hat,
/// weapon or shield).
pub fn paperdoll_info(kind: SheetKind, entry_id: u32, offset: u32) -> FrameInfo {
    use FrameAction::{Attack, Cast, Ranged, SitChair, SitFloor, Stand, Walk};
    use FrameFacing::{Down, Left};
    use PreviewWeapon::{Any, Melee, Ranged as RangedWeapon};

    match kind {
        SheetKind::Hair => {
            let colour = offset / 4 + 1;
            let (facing, part, hint) = match offset % 4 {
                0 => (
                    Down,
                    "Front Base",
                    "Base layer behind the body in every action",
                ),
                1 => (
                    Down,
                    "Front Top",
                    "Top layer in front of the body in every action",
                ),
                2 => (
                    Left,
                    "Back Base",
                    "Base layer behind the body in every action",
                ),
                _ => (
                    Left,
                    "Back Top",
                    "Top layer in front of the body in every action",
                ),
            };
            FrameInfo::actor(format!("Color {colour} {part}"), facing, Stand, 0).with_hint(hint)
        }
        SheetKind::Hat => match offset {
            0 => FrameInfo::actor("Front", Down, Stand, 0).with_hint("Used in every action"),
            2 => FrameInfo::actor("Back", Left, Stand, 0)
                .with_hint("Used in every action, back view"),
            _ => FrameInfo::unused(),
        },
        SheetKind::Boots => match offset {
            0 => FrameInfo::actor("Stand Down", Down, Stand, 0)
                .with_hint("Also used in Attack 1 and Cast"),
            1 => FrameInfo::actor("Stand Left", Left, Stand, 0)
                .with_hint("Also used in Attack 1 and Cast"),
            2..=5 => FrameInfo::actor(
                format!("Walk Down {}", offset - 1),
                Down,
                Walk,
                (offset - 2) as u8,
            ),
            6..=9 => FrameInfo::actor(
                format!("Walk Left {}", offset - 5),
                Left,
                Walk,
                (offset - 6) as u8,
            ),
            10 => FrameInfo::actor("Attack Down 2", Down, Attack, 1)
                .with_weapon(Any)
                .with_hint("Also used in ranged attacks"),
            11 => FrameInfo::actor("Attack Left 2", Left, Attack, 1)
                .with_weapon(Any)
                .with_hint("Also used in ranged attacks"),
            12 => FrameInfo::actor("Sit Chair Down", Down, SitChair, 0),
            13 => FrameInfo::actor("Sit Chair Left", Left, SitChair, 0),
            14 => FrameInfo::actor("Sit Floor Down", Down, SitFloor, 0),
            15 => FrameInfo::actor("Sit Floor Left", Left, SitFloor, 0),
            _ => FrameInfo::unused_facing(if offset.is_multiple_of(2) { Down } else { Left }),
        },
        SheetKind::Armor => match offset {
            0 => FrameInfo::actor("Stand Down", Down, Stand, 0),
            1 => FrameInfo::actor("Stand Left", Left, Stand, 0),
            2..=5 => FrameInfo::actor(
                format!("Walk Down {}", offset - 1),
                Down,
                Walk,
                (offset - 2) as u8,
            ),
            6..=9 => FrameInfo::actor(
                format!("Walk Left {}", offset - 5),
                Left,
                Walk,
                (offset - 6) as u8,
            ),
            10 => FrameInfo::actor("Cast Down", Down, Cast, 0),
            11 => FrameInfo::actor("Cast Left", Left, Cast, 0),
            12 => FrameInfo::actor("Attack Down 1", Down, Attack, 0).with_weapon(Melee),
            13 => FrameInfo::actor("Attack Down 2", Down, Attack, 1).with_weapon(Melee),
            14 => FrameInfo::actor("Attack Left 1", Left, Attack, 0).with_weapon(Melee),
            15 => FrameInfo::actor("Attack Left 2", Left, Attack, 1).with_weapon(Melee),
            16 => FrameInfo::actor("Sit Chair Down", Down, SitChair, 0),
            17 => FrameInfo::actor("Sit Chair Left", Left, SitChair, 0),
            18 => FrameInfo::actor("Sit Floor Down", Down, SitFloor, 0),
            19 => FrameInfo::actor("Sit Floor Left", Left, SitFloor, 0),
            20 => FrameInfo::actor("Ranged Attack Down", Down, Ranged, 1).with_weapon(RangedWeapon),
            21 => FrameInfo::actor("Ranged Attack Left", Left, Ranged, 1).with_weapon(RangedWeapon),
            _ => FrameInfo::unused_facing(if offset.is_multiple_of(2) { Down } else { Left }),
        },
        SheetKind::Weapon => {
            let ranged = is_ranged_weapon_graphic(entry_id);
            match offset {
                0 => FrameInfo::actor("Stand Down", Down, Stand, 0),
                1 => FrameInfo::actor("Stand Left", Left, Stand, 0),
                2..=5 => FrameInfo::actor(
                    format!("Walk Down {}", offset - 1),
                    Down,
                    Walk,
                    (offset - 2) as u8,
                ),
                6..=9 => FrameInfo::actor(
                    format!("Walk Left {}", offset - 5),
                    Left,
                    Walk,
                    (offset - 6) as u8,
                ),
                10 => FrameInfo::actor("Cast Down", Down, Cast, 0),
                11 => FrameInfo::actor("Cast Left", Left, Cast, 0),
                12 if !ranged => {
                    FrameInfo::actor("Attack Down 1", Down, Attack, 0).with_weapon(Melee)
                }
                13 if !ranged => {
                    FrameInfo::actor("Attack Down 2", Down, Attack, 1).with_weapon(Melee)
                }
                14 if !ranged => {
                    FrameInfo::actor("Attack Left 1", Left, Attack, 0).with_weapon(Melee)
                }
                15 if !ranged => {
                    FrameInfo::actor("Attack Left 2", Left, Attack, 1).with_weapon(Melee)
                }
                16 if !ranged => FrameInfo::actor("Attack Down 2 (top)", Down, Attack, 1)
                    .with_weapon(Melee)
                    .with_hint("Drawn on top of Attack Down 2"),
                17 if ranged => FrameInfo::actor("Ranged Attack Down", Down, Ranged, 1)
                    .with_weapon(RangedWeapon),
                18 if ranged => FrameInfo::actor("Ranged Attack Left", Left, Ranged, 1)
                    .with_weapon(RangedWeapon),
                _ => FrameInfo::unused_facing(if offset.is_multiple_of(2) { Down } else { Left }),
            }
        }
        SheetKind::Shield => {
            if is_back_shield_graphic(entry_id) {
                match offset {
                    0 => FrameInfo::actor("Stand Down", Down, Stand, 0)
                        .with_hint("Also used for walk, cast and sitting"),
                    1 => FrameInfo::actor("Stand Left", Left, Stand, 0)
                        .with_hint("Also used for walk, cast and sitting"),
                    2 => FrameInfo::actor("Attack Down", Down, Attack, 1)
                        .with_weapon(Any)
                        .with_hint("Used in melee and ranged attacks"),
                    3 => FrameInfo::actor("Attack Left", Left, Attack, 1)
                        .with_weapon(Any)
                        .with_hint("Used in melee and ranged attacks"),
                    _ => {
                        FrameInfo::unused_facing(if offset.is_multiple_of(2) { Down } else { Left })
                    }
                }
            } else {
                match offset {
                    0 => FrameInfo::actor("Stand Down", Down, Stand, 0),
                    1 => FrameInfo::actor("Stand Left", Left, Stand, 0),
                    2..=5 => FrameInfo::actor(
                        format!("Walk Down {}", offset - 1),
                        Down,
                        Walk,
                        (offset - 2) as u8,
                    ),
                    6..=9 => FrameInfo::actor(
                        format!("Walk Left {}", offset - 5),
                        Left,
                        Walk,
                        (offset - 6) as u8,
                    ),
                    10 => FrameInfo::actor("Cast Down", Down, Cast, 0),
                    11 => FrameInfo::actor("Cast Left", Left, Cast, 0),
                    12 => FrameInfo::actor("Attack Down 1", Down, Attack, 0).with_weapon(Melee),
                    13 => FrameInfo::actor("Attack Down 2", Down, Attack, 1).with_weapon(Melee),
                    14 => FrameInfo::actor("Attack Left 1", Left, Attack, 0).with_weapon(Melee),
                    15 => FrameInfo::actor("Attack Left 2", Left, Attack, 1).with_weapon(Melee),
                    _ => {
                        FrameInfo::unused_facing(if offset.is_multiple_of(2) { Down } else { Left })
                    }
                }
            }
        }
        _ => FrameInfo::unused(),
    }
}

/// The client meaning of one NPC graphic sheet offset (`gfx021`).
pub fn npc_info(entry_id: u32, offset: u32) -> FrameInfo {
    use FrameAction::{AltAttack, Attack, Stand, Walk};
    use FrameFacing::{Down, Left};

    match offset {
        0 => FrameInfo::actor("Stand Down", Down, Stand, 0),
        1 => {
            let idle = defaults_03x_shared()
                .npc(i64::from(entry_id))
                .is_some_and(|row| row.idle_animation);
            if idle {
                FrameInfo::actor("Idle Down", Down, Stand, 1)
            } else {
                FrameInfo::unused_facing(Down)
            }
        }
        2 => FrameInfo::actor("Stand Left", Left, Stand, 0),
        3 => {
            let idle = defaults_03x_shared()
                .npc(i64::from(entry_id))
                .is_some_and(|row| row.idle_animation);
            if idle {
                FrameInfo::actor("Idle Left", Left, Stand, 1)
            } else {
                FrameInfo::unused_facing(Left)
            }
        }
        4..=7 => FrameInfo::actor(
            format!("Walk Down {}", offset - 3),
            Down,
            Walk,
            (offset - 4) as u8,
        ),
        8..=11 => FrameInfo::actor(
            format!("Walk Left {}", offset - 7),
            Left,
            Walk,
            (offset - 8) as u8,
        ),
        12 => FrameInfo::actor("Attack Down 1", Down, Attack, 0),
        13 => FrameInfo::actor("Attack Down 2", Down, Attack, 1),
        14 => FrameInfo::actor("Attack Left 1", Left, Attack, 0),
        15 => FrameInfo::actor("Attack Left 2", Left, Attack, 1),
        16 => FrameInfo::actor("Alt Attack Down", Down, AltAttack, 0),
        17 => FrameInfo::actor("Alt Attack Left", Left, AltAttack, 0),
        _ => FrameInfo::unused_facing(if offset.is_multiple_of(2) { Down } else { Left }),
    }
}

/// The client meaning of one character-body sheet frame (`gfx008`).
pub fn body_info(action: BodyAction, skin: u32, gender: u8, facing: u8, frame: u8) -> FrameInfo {
    let gender_name = if gender == 0 { "Female" } else { "Male" };
    let side = if facing == 0 {
        FrameFacing::Down
    } else {
        FrameFacing::Left
    };
    match action {
        BodyAction::Stand => FrameInfo::actor(
            format!("Stand {gender_name} {}", side.label()),
            side,
            FrameAction::Stand,
            0,
        ),
        BodyAction::Walk => FrameInfo::actor(
            format!("Walk {gender_name} {} {}", side.label(), frame + 1),
            side,
            FrameAction::Walk,
            frame,
        ),
        BodyAction::Attack => FrameInfo::actor(
            format!("Attack {gender_name} {} {}", side.label(), frame + 1),
            side,
            FrameAction::Attack,
            frame,
        )
        .with_weapon(PreviewWeapon::Melee),
        BodyAction::Cast => FrameInfo::actor(
            format!("Cast {gender_name} {}", side.label()),
            side,
            FrameAction::Cast,
            0,
        ),
        BodyAction::ChairSit => FrameInfo::actor(
            format!("Sit Chair {gender_name} {}", side.label()),
            side,
            FrameAction::SitChair,
            0,
        ),
        BodyAction::FloorSit => FrameInfo::actor(
            format!("Sit Floor {gender_name} {}", side.label()),
            side,
            FrameAction::SitFloor,
            0,
        ),
        BodyAction::Ranged => FrameInfo::actor(
            format!("Ranged Attack {gender_name} {}", side.label()),
            side,
            FrameAction::Ranged,
            1,
        )
        .with_weapon(PreviewWeapon::Ranged),
        BodyAction::Face => FrameInfo {
            caption: format!("Face Strip {gender_name}"),
            hint: "Eleven emote faces on one strip".to_owned(),
            facing: None,
            action: FrameAction::Stand,
            step: 0,
            used: true,
            weapon: PreviewWeapon::Any,
            mode: FrameMode::Picture,
        },
        BodyAction::Kind => {
            // `GetKindFrameRect` columns: 0/1 normal front/back, 2/3 attack
            // front/back (`K/Gfx_global_sprites.cpp:260-274`,
            // `K/Sys_players.cpp` kind layers).
            let (side, action, step, number) = match frame {
                0 => (FrameFacing::Down, FrameAction::Stand, 0, 1),
                1 => (FrameFacing::Left, FrameAction::Stand, 0, 1),
                2 => (FrameFacing::Down, FrameAction::Ranged, 1, 2),
                _ => (FrameFacing::Left, FrameAction::Ranged, 1, 2),
            };
            let mut info = FrameInfo::actor(
                format!("Kind Skin {skin} {} {number}", side.label()),
                side,
                action,
                step,
            );
            if step == 1 {
                info = info.with_weapon(PreviewWeapon::Ranged);
            }
            info
        }
    }
}

/// The client meaning of one effect frame (`gfx024`).
pub fn effect_info(entry_id: u32, layer: u8, frame: u32, frames: u32) -> FrameInfo {
    let effect_id = u8::try_from(entry_id.saturating_sub(1)).ok();
    let enabled = effect_id
        .and_then(|id| defaults_03x_shared().effect(id).cloned())
        .is_some_and(|row| match layer {
            0 => row.behind,
            1 => row.blend,
            _ => row.front,
        });
    if !enabled {
        return FrameInfo::unused();
    }
    let layer_name = match layer {
        0 => "Base",
        1 => "Blend",
        _ => "Solid",
    };
    let caption = if frames <= 1 {
        layer_name.to_owned()
    } else {
        format!("{layer_name} {}", frame + 1)
    };
    FrameInfo {
        caption,
        hint: String::new(),
        facing: None,
        action: FrameAction::Stand,
        step: 0,
        used: true,
        weapon: PreviewWeapon::Any,
        mode: FrameMode::Effect { frame },
    }
}

pub fn spell_icon_info(frame: u32) -> FrameInfo {
    let highlighted = frame == 1;
    FrameInfo {
        caption: if highlighted { "Highlighted" } else { "Normal" }.to_owned(),
        hint: String::new(),
        facing: None,
        action: FrameAction::Stand,
        step: 0,
        used: true,
        weapon: PreviewWeapon::Any,
        mode: FrameMode::SpellIcon { highlighted },
    }
}

pub fn map_item_info(offset: u32) -> FrameInfo {
    match offset % 2 {
        0 => FrameInfo {
            caption: "Ground".to_owned(),
            hint: String::new(),
            facing: None,
            action: FrameAction::Stand,
            step: 0,
            used: true,
            weapon: PreviewWeapon::Any,
            mode: FrameMode::MapItemGround,
        },
        _ => FrameInfo {
            caption: "Inventory Icon".to_owned(),
            hint: String::new(),
            facing: None,
            action: FrameAction::Stand,
            step: 0,
            used: true,
            weapon: PreviewWeapon::Any,
            mode: FrameMode::MapItemIcon,
        },
    }
}

/// Returns the single table entry for any sheet role. `entry_id` is the
/// sheet entry's own graphic id (the client tests ranged weapons, back
/// shields, NPC idle animation and effect layers by that number).
pub fn frame_info(role: SheetRole, entry_id: u32) -> FrameInfo {
    match role {
        SheetRole::Npc { offset, .. } => npc_info(entry_id, offset),
        SheetRole::Paperdoll { kind, offset } => paperdoll_info(kind, entry_id, offset),
        SheetRole::Body {
            action,
            skin,
            gender,
            facing,
            frame,
        } => body_info(action, skin, gender, facing, frame),
        SheetRole::Effect {
            layer,
            frame,
            frames,
        } => effect_info(entry_id, layer, frame, frames),
        SheetRole::SpellIcon { frame } => spell_icon_info(frame),
        SheetRole::MapItem { icon } => map_item_info(u32::from(icon)),
        SheetRole::MapStrip { frame } => FrameInfo {
            caption: format!("Frame {}", frame + 1),
            hint: String::new(),
            facing: None,
            action: FrameAction::Stand,
            step: 0,
            used: true,
            weapon: PreviewWeapon::Any,
            mode: FrameMode::Picture,
        },
        SheetRole::Generic => FrameInfo {
            caption: "Bitmap".to_owned(),
            hint: String::new(),
            facing: None,
            action: FrameAction::Stand,
            step: 0,
            used: true,
            weapon: PreviewWeapon::Any,
            mode: FrameMode::Picture,
        },
    }
}

/// The character pose step for a preview, keeping the selected action's
/// facing while cycling the action's visible steps. Static poses keep `step`.
pub fn preview_character_step(action: FrameAction, step: u8, playing: bool, passes: u64) -> u8 {
    if !playing {
        return step;
    }
    match action {
        FrameAction::Walk | FrameAction::Attack | FrameAction::Ranged | FrameAction::Cast => {
            (passes % 4) as u8
        }
        FrameAction::Stand
        | FrameAction::SitChair
        | FrameAction::SitFloor
        | FrameAction::AltAttack => step,
    }
}

/// The NPC pose step for a preview. With playing on, idle NPCs alternate
/// their two stand frames and walk/attack cycle their four steps.
pub fn preview_npc_step(
    action: FrameAction,
    step: u8,
    playing: bool,
    passes: u64,
    idle_animation: bool,
) -> u8 {
    if !playing {
        return step;
    }
    match action {
        FrameAction::Stand => {
            if idle_animation {
                const RAW: [u8; 5] = [0, 1, 2, 3, 255];
                u8::from(RAW[(passes % 5) as usize] > 1)
            } else {
                0
            }
        }
        FrameAction::Walk
        | FrameAction::Attack
        | FrameAction::Ranged
        | FrameAction::Cast
        | FrameAction::AltAttack => (passes % 4) as u8,
        FrameAction::SitChair | FrameAction::SitFloor => step,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_shields_and_ranged_weapons_depend_on_the_entry_id() {
        let back = paperdoll_info(SheetKind::Shield, 10, 2);
        assert_eq!(back.caption, "Attack Down");
        assert_eq!(back.facing, Some(FrameFacing::Down));
        assert_eq!(back.action, FrameAction::Attack);
        assert!(back.used);
        let normal = paperdoll_info(SheetKind::Shield, 2, 2);
        assert_eq!(normal.caption, "Walk Down 1");
        let unused = paperdoll_info(SheetKind::Shield, 10, 4);
        assert!(!unused.used);
        assert_eq!(unused.caption, "Not used by the game");

        let bow = paperdoll_info(SheetKind::Weapon, 42, 17);
        assert_eq!(bow.caption, "Ranged Attack Down");
        assert_eq!(bow.facing, Some(FrameFacing::Down));
        assert_eq!(bow.action, FrameAction::Ranged);
        let sword = paperdoll_info(SheetKind::Weapon, 1, 17);
        assert!(!sword.used);
        let top = paperdoll_info(SheetKind::Weapon, 1, 16);
        assert_eq!(top.caption, "Attack Down 2 (top)");
    }

    #[test]
    fn hat_and_body_frames_name_their_real_direction_and_step() {
        let hat_back = paperdoll_info(SheetKind::Hat, 1, 2);
        assert_eq!(hat_back.facing, Some(FrameFacing::Left));
        assert_eq!(hat_back.action, FrameAction::Stand);
        assert!(!paperdoll_info(SheetKind::Hat, 1, 1).used);

        let body_walk = body_info(BodyAction::Walk, 0, 0, 0, 2);
        assert_eq!(body_walk.caption, "Walk Female Down 3");
        assert_eq!(body_walk.step, 2);
        let body_ranged = body_info(BodyAction::Ranged, 0, 1, 1, 0);
        assert_eq!(body_ranged.step, 1);
        assert_eq!(body_ranged.facing, Some(FrameFacing::Left));
    }

    #[test]
    fn npc_idle_frames_exist_only_for_graphics_with_idle_animation() {
        // Graphic 22 has idle animation in the client table; 7 (goat) does not.
        assert_eq!(npc_info(22, 1).caption, "Idle Down");
        assert_eq!(npc_info(22, 1).step, 1);
        assert!(!npc_info(7, 1).used);
        assert!(!npc_info(7, 18).used);
        assert_eq!(npc_info(22, 13).action, FrameAction::Attack);
        assert_eq!(npc_info(22, 13).step, 1);
    }
}
