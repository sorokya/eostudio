//! NPC sprite scene builder (`gfx021`; `docs/rendering/actors.md` §1).

use crate::types::{BitmapRef, BitmapSource, Blend, Sprite};

use super::tables::NPC_OFFSETS;
use super::{Direction, NpcAction};

/// Maximum valid ENF graphic id (`MAX_NPC_GRAPHICS = 240`,
/// `K/Sys_npcs.h:9`; `K/Sys_npcs.cpp:839-842`; `docs/rendering/actors.md` §1.1).
pub const MAX_NPC_GRAPHIC: i64 = 240;

/// Ported per-graphic NPC data (`K/Sys_npcs.cpp:17-319`;
/// `docs/rendering/actors.md` §1.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NpcGraphicInfo {
    /// Base frame offset `frame_offsets[g - 1]`; `y` always lifts the sprite,
    /// `x` moves it right for Down/Left and left for Up/Right.
    pub frame_offset: (i32, i32),
    /// Attack offset `attack_frame_offsets[g - 1]` applied on attack frame 7.
    pub attack_offset: (i32, i32),
    /// Label/balloon/health-bar head height (`head_heights[g - 1]`); does not
    /// move the sprite rectangle (`K/Gfx_global_npcs.cpp:33-34`).
    pub head_height: i32,
    /// `has_idle_animation[g - 1]`.
    pub idle_animation: bool,
}

/// Returns the ported offset/idle data for a valid ENF graphic id `1..=240`.
///
/// Graphics 171..=240 have the client's zero-initialised defaults (no
/// offsets, no head height, no idle animation) because only indices `0..=169`
/// are assigned (`K/Sys_npcs.cpp:17-319`; `docs/rendering/actors.md` §1.6).
pub fn npc_graphic_info(graphic: i64) -> Option<NpcGraphicInfo> {
    if !(1..=MAX_NPC_GRAPHIC).contains(&graphic) {
        return None;
    }
    let index = usize::try_from(graphic - 1).ok()?;
    let offset = NPC_OFFSETS.get(index).copied().unwrap_or_default();
    Some(NpcGraphicInfo {
        frame_offset: offset.frame,
        attack_offset: offset.attack,
        head_height: offset.head,
        idle_animation: offset.idle,
    })
}

/// Builds the sprites for one NPC (`docs/rendering/actors.md` §1).
///
/// `graphic` is the raw ENF `graphic_id`; valid values are `1..=240`, and
/// other values produce no sprites (`K/Sys_npcs.cpp:839-842`,
/// `docs/rendering/actors.md` §1.1). `anchor` is the tile's top-left origin in
/// view space (`docs/rendering/map.md` §2.2); the NPC anchor is
/// `anchor + (31, 40)` (`K/TMainForm.cpp:2084-2085`,
/// `docs/rendering/actors.md` §1.2).
///
/// `source` supplies the frame size from the first resource
/// `40 * graphic + 61`; every frame in all four NPC sheets has that size
/// (`K/Gfx_npc.cpp:59-90`; `docs/rendering/actors.md` §0.2, §1.1).
///
/// `action` and `frame` are the state and step from [`super::npc_frame_for`] /
/// [`crate::Clock`]. `alpha` is `None` for the client's default opaque alpha
/// (`-1` -> 255); `Some(a)` with `a < 255` uses the alpha blend. The attack and
/// alternate-attack branches always draw opaque (`K/Gfx_global_npcs.cpp:86-96,
/// 103-110, 153-165, 176-187`; `docs/rendering/actors.md` §1.5).
pub fn npc_sprites(
    graphic: i64,
    direction: Direction,
    action: NpcAction,
    frame: u8,
    anchor: (i32, i32),
    alpha: Option<u8>,
    source: &dyn BitmapSource,
) -> Vec<Sprite> {
    let Some(base) = standing_resource(graphic) else {
        return Vec::new();
    };
    let Some(frame_size) = source.size(BitmapRef::new(21, base)) else {
        return Vec::new();
    };
    npc_sprites_with_size(graphic, direction, action, frame, anchor, alpha, frame_size)
}

/// Builds the sprites for one NPC with an explicit frame size `(width, height)`
/// from the first frame bitmap `40 * graphic + 61` (`K/Gfx_npc.cpp:59-90`).
pub fn npc_sprites_with_size(
    graphic: i64,
    direction: Direction,
    action: NpcAction,
    frame: u8,
    anchor: (i32, i32),
    alpha: Option<u8>,
    frame_size: (u32, u32),
) -> Vec<Sprite> {
    let Some(base) = standing_resource(graphic) else {
        return Vec::new();
    };
    let Some(info) = npc_graphic_info(graphic) else {
        return Vec::new();
    };

    let width = i32::try_from(frame_size.0).unwrap_or(i32::MAX);
    let height = i32::try_from(frame_size.1).unwrap_or(i32::MAX);
    // Tile origin -> NPC anchor (`K/TMainForm.cpp:2084-2085`; actors.md §1.2).
    let npc_x = anchor.0.saturating_add(31);
    let npc_y = anchor.1.saturating_add(40);

    // Bottom-centred rectangle on the anchor, then the base per-graphic offset
    // (`K/Gfx_global_npcs.cpp:23-49`; actors.md §1.2).
    let mut left = npc_x.saturating_sub(width / 2);
    let mut top = npc_y.saturating_sub(height);
    let mirrored = direction.is_mirrored();
    let (frame_x, frame_y) = info.frame_offset;
    top = top.saturating_sub(frame_y);
    if mirrored {
        left = left.saturating_sub(frame_x);
    } else {
        left = left.saturating_add(frame_x);
    }

    let slot: u8;
    let mut blend = alpha_blend(alpha);
    match action {
        NpcAction::Stand => {
            // Sheet frame 1 is only loaded for graphics with idle animation.
            slot = if frame != 0 && info.idle_animation {
                1
            } else {
                0
            };
        }
        NpcAction::Walk => {
            let step = i32::from(frame.min(3));
            // Walk offsets use `walk_direction`; a previewer uses one facing
            // (`K/Gfx_global_npcs.cpp:113-150`; actors.md §1.3).
            match direction {
                Direction::Down => {
                    let dx = 32 - (8 * step + 8);
                    let dy = 16 - (4 * step + 4);
                    left = left.saturating_add(dx);
                    top = top.saturating_sub(dy);
                }
                Direction::Left => {
                    let dx = 32 - (8 * step + 8);
                    let dy = 16 - (4 * step + 4);
                    left = left.saturating_add(dx);
                    top = top.saturating_add(dy);
                }
                Direction::Up => {
                    left = 8 * step + left - 24;
                    top -= 4 * step - 12;
                }
                Direction::Right => {
                    left = 8 * step + left - 24;
                    top = 4 * step + top - 12;
                }
            }
            slot = u8::try_from(step + 2).unwrap_or(5);
        }
        NpcAction::Attack => {
            if frame <= 3 {
                // attack_frame + 6 clamped at 7 (`K/Gfx_global_npcs.cpp:50-57`).
                slot = if frame == 0 { 6 } else { 7 };
                if frame >= 1 {
                    let (attack_x, attack_y) = info.attack_offset;
                    if mirrored {
                        left = left.saturating_sub(attack_x);
                    } else {
                        left = left.saturating_add(attack_x);
                    }
                    if direction.is_front_side() {
                        top = top.saturating_sub(attack_y);
                    } else {
                        top = top.saturating_add(attack_y);
                    }
                }
                // The attack branch always blits opaque (actors.md §1.5).
                blend = Blend::Keyed;
            } else {
                // Past the four-pass attack window, the client falls through
                // to the standing branch (`K/Gfx_global_npcs.cpp:50-96,167-187`).
                slot = 0;
            }
        }
        NpcAction::AltAttack => {
            if frame <= 2 {
                slot = 8;
                // Alternate attack always blits opaque (actors.md §1.5).
                blend = Blend::Keyed;
            } else {
                // Pass value 3 falls through to the standing branch
                // (`K/Gfx_global_npcs.cpp:98-111`; actors.md §1.3-1.4).
                slot = 0;
            }
        }
    }

    let Some(offset) = frame_resource_offset(slot, direction.uses_front_sheet()) else {
        return Vec::new();
    };
    let Some(resource) = base.checked_add(offset) else {
        return Vec::new();
    };

    vec![Sprite {
        src: BitmapRef::new(21, resource),
        src_rect: None,
        dst: (left, top),
        flip_x: mirrored,
        blend,
    }]
}

fn standing_resource(graphic: i64) -> Option<u32> {
    if !(1..=MAX_NPC_GRAPHIC).contains(&graphic) {
        return None;
    }
    // `R = 40 * g + 61` (`K/Gfx_mapnpcs.cpp:68,243`;
    // `crates/eostudio-core/src/gfx_ids.rs:61-77`; actors.md §1.1).
    eostudio_core::gfx_ids::npc_standing_frame(graphic)
}

/// Resource offset from `R = 40 * g + 61` for a sheet frame slot and side
/// (`K/Gfx_mapnpcs.cpp:68-155`; `docs/rendering/actors.md` §1.1).
fn frame_resource_offset(slot: u8, front: bool) -> Option<u32> {
    let offset = match (slot, front) {
        (0, true) => 0,
        (0, false) => 2,
        (1, true) => 1,
        (1, false) => 3,
        (2, true) => 4,
        (2, false) => 8,
        (3, true) => 5,
        (3, false) => 9,
        (4, true) => 6,
        (4, false) => 10,
        (5, true) => 7,
        (5, false) => 11,
        (6, true) => 12,
        (6, false) => 14,
        (7, true) => 13,
        (7, false) => 15,
        (8, true) => 16,
        (8, false) => 17,
        _ => return None,
    };
    Some(offset)
}

fn alpha_blend(alpha: Option<u8>) -> Blend {
    match alpha {
        None | Some(255) => Blend::Keyed,
        Some(alpha) => Blend::Alpha(alpha),
    }
}
