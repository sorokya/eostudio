//! Actor scene builders (M4 R3).
//!
//! NPC sprites and player characters follow `docs/rendering/actors.md` (the
//! 0.3.29K client's `Gfx_global_npcs.cpp`, `Gfx_global_sprites.cpp`,
//! `Sys_players.cpp`, `Sys_npcs.cpp` and the `Gfx_player.cpp` sheet
//! compositor). Every entry point takes the map tile's top-left/origin in
//! view-space pixels as defined by `docs/rendering/map.md` §2.2:
//! `(scroll_x + 32*x - 32*y + 278, scroll_y + 16*x + 16*y + 134)`.
//!
//! The returned [`Sprite`] list is in client draw order; there is no depth
//! key. Actor overlays (name tags, health bars, balloons and emote bubbles)
//! and map-authored shadow tiles are not part of these builders.

mod character;
mod npc;
mod preview;

pub use character::{
    Appearance, CharacterLayer, DollGraphic, EquipSlot, Equipment, PLAYER_FRAME_HEIGHT,
    PLAYER_FRAME_WIDTH, character_layer_plan, character_sprites, character_sprites_with_blend,
    doll_from_item,
};
pub use npc::{
    NPC_PREVIEW_TRANSLUCENT_ALPHA, NpcGraphicInfo, npc_graphic_info, npc_graphic_info_with,
    npc_preview_alpha, npc_preview_alpha_with, npc_preview_sprites, npc_sprites,
    npc_sprites_with_size, npc_sprites_with_size_and_tables,
};
pub use preview::{ActorPreview, character_scene, npc_scene};

use crate::Clock;

/// Client facing direction (`K/Sys_player.h:18-25`; `docs/rendering/actors.md` §0.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    Down = 0,
    Left = 1,
    Up = 2,
    Right = 3,
}

impl Direction {
    /// All four directions in client numeric order.
    pub const ALL: [Self; 4] = [Self::Down, Self::Left, Self::Up, Self::Right];

    /// The client's numeric value (`FacingDirection_*`).
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Parses a client numeric direction.
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Down),
            1 => Some(Self::Left),
            2 => Some(Self::Up),
            3 => Some(Self::Right),
            _ => None,
        }
    }

    /// Whether the final frame blit is horizontally mirrored: `Up` and `Right`
    /// (`direction >= FacingDirection_Up`; `K/Gfx_global_sprites.cpp:468-477`,
    /// `docs/rendering/actors.md` §0.3).
    pub const fn is_mirrored(self) -> bool {
        matches!(self, Self::Up | Self::Right)
    }

    /// Whether the front sheet (Down-facing pixels) is used: `Down` and
    /// `Right`. `Left` and `Up` use the back sheet (Left-facing pixels)
    /// (`K/Gfx_global_sprites.cpp:530-536`, `docs/rendering/actors.md` §0.3).
    pub const fn uses_front_sheet(self) -> bool {
        matches!(self, Self::Down | Self::Right)
    }

    /// Whether the direction is in the client's `Down`/`Right` group, which
    /// selects the front/attack y offsets (`docs/rendering/actors.md` §1.3).
    pub const fn is_front_side(self) -> bool {
        matches!(self, Self::Down | Self::Right)
    }
}

/// Character gender. The client stores `0` female, `1` male
/// (`K/Sys_player.h:159-181`; `docs/rendering/actors.md` §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Gender {
    #[default]
    Female = 0,
    Male = 1,
}

impl Gender {
    /// The client's numeric gender value (0 female, 1 male).
    pub const fn as_i32(self) -> i32 {
        self as i32
    }

    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// The four NPC sprite states (`K/Gfx_global_npcs.cpp:50-188`;
/// `docs/rendering/actors.md` §1.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NpcAction {
    /// Standing/idle: `frame` is the idle sheet frame (`0` or `1`, from
    /// [`Clock::npc_idle_frame`]).
    Stand,
    /// Walking: `frame` is the walk step `0..=3` from
    /// [`Clock::npc_walk_frame`]; the sheet frame is `frame + 2`.
    Walk,
    /// Attacking: `frame` is the attack step `0..=3` from
    /// [`Clock::npc_attack_frame`]; step 0 draws sheet frame 6, steps 1..=3
    /// draw sheet frame 7 with the per-graphic attack offset.
    Attack,
    /// Alternate attack: `frame` is the step `0..=3` from
    /// [`Clock::npc_alt_attack_frame`]; steps 0..=2 draw sheet frame 8 and
    /// step 3 falls through to the standing branch
    /// (`K/Gfx_global_npcs.cpp:98-111`; `docs/rendering/actors.md` §1.3-1.4).
    AltAttack,
}

/// Player character action states (`K/Gfx_global_sprites.cpp:480-1175`;
/// `docs/rendering/actors.md` §2.3-2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CharacterAction {
    /// Standing, sheet slot 0.
    Stand,
    /// Walking: `frame` is the walk step `0..=3` from
    /// [`Clock::player_walk_frame`]; sheet slot `frame + 1`.
    Walk,
    /// Melee or ranged attack depending on the equipped weapon's doll graphic
    /// (`IsRangedWeapon`; `K/Sys_weaponmap.cpp:57-65`,
    /// `docs/rendering/actors.md` §0.2, §2.3.3): `frame` is the attack step
    /// `0..=3` from [`Clock::player_attack_frame`]. Melee draws slot 5 on
    /// step 0 and slot 6 on steps 1..=3; ranged draws slot 10 on steps 1,2
    /// and standing on steps 0,3.
    Attack,
    /// Spell cast: `frame` is the cast step `0..=3` from
    /// [`Clock::player_cast_frame`]; steps 0..=2 draw slot 7 and step 3
    /// draws standing (`K/Gfx_global_sprites.cpp:679-704`).
    Cast,
    /// Sitting on the floor, sheet slot 9.
    SitFloor,
    /// Sitting on a chair, sheet slot 8.
    SitChair,
    /// Explicit ranged attack branch (`PlayerFrame_RangedAttack`, slot 10):
    /// steps 1,2 draw slot 10, steps 0,3 draw standing. `Attack` enters this
    /// branch automatically for ranged weapons; this variant lets a preview
    /// force it (`K/Gfx_global_sprites.cpp:484-541`,
    /// `docs/rendering/actors.md` §2.3.3-2.4).
    Ranged,
}

/// Maps a [`Clock`] to an NPC action frame using the R1a clock helpers, or
/// `None` while a walk/attack action has finished.
///
/// `Stand` always returns `Some(idle sheet frame)` using the graphic's
/// `has_idle_animation` flag (`K/Sys_npcs.cpp:345-353`;
/// `docs/rendering/actors.md` §1.4). The other actions use
/// [`Clock::npc_walk_frame`], [`Clock::npc_attack_frame`] and
/// [`Clock::npc_alt_attack_frame`].
pub fn npc_frame_for_with(
    clock: Clock,
    tables: &eostudio_core::client_tables::ClientTables,
    graphic: i64,
    action: NpcAction,
    started_at: u64,
) -> Option<u8> {
    match action {
        NpcAction::Stand => {
            let idle = tables.npc(graphic).is_some_and(|info| info.idle_animation);
            Some(clock.npc_idle_frame(idle))
        }
        NpcAction::Walk => clock.npc_walk_frame(started_at),
        NpcAction::Attack => clock.npc_attack_frame(started_at),
        NpcAction::AltAttack => clock.npc_alt_attack_frame(started_at),
    }
}

pub fn npc_frame_for(clock: Clock, graphic: i64, action: NpcAction, started_at: u64) -> Option<u8> {
    let tables = eostudio_core::client_tables::defaults_03x_shared();
    npc_frame_for_with(clock, &tables, graphic, action, started_at)
}

/// Maps a [`Clock`] to a character action frame using the R1a clock helpers,
/// or `None` while a walk/attack/cast action has finished. Static states
/// (`Stand`, `SitFloor`, `SitChair`) return `Some(0)`.
pub fn character_frame_for(clock: Clock, action: CharacterAction, started_at: u64) -> Option<u8> {
    match action {
        CharacterAction::Stand | CharacterAction::SitFloor | CharacterAction::SitChair => Some(0),
        CharacterAction::Walk => clock.player_walk_frame(started_at),
        CharacterAction::Attack | CharacterAction::Ranged => clock.player_attack_frame(started_at),
        CharacterAction::Cast => clock.player_cast_frame(started_at),
    }
}

#[cfg(test)]
mod tests;
