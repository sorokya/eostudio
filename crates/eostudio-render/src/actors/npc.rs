//! NPC sprite scene builder (`gfx021`; `docs/rendering/actors.md` §1).

use eostudio_core::client_tables::ClientTables;

use crate::types::{BitmapRef, BitmapSource, Blend, Sprite};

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
    /// Wraith graphics drawn translucent.
    pub see_through: bool,
}

/// Returns the ported offset/idle data for a valid ENF graphic id `1..=240`.
///
/// Graphics 171..=240 have the client's zero-initialised defaults (no
/// offsets, no head height, no idle animation) because only indices `0..=169`
/// are assigned (`K/Sys_npcs.cpp:17-319`; `docs/rendering/actors.md` §1.6).
pub fn npc_graphic_info_with(tables: &ClientTables, graphic: i64) -> Option<NpcGraphicInfo> {
    let row = tables.npc(graphic)?;
    Some(NpcGraphicInfo {
        // The legacy view uses the client's positive-up y; the table stores
        // screen-down y as documented in eostudio_core::client_tables.
        frame_offset: (row.x, -row.y),
        attack_offset: (row.attack_x, -row.attack_y),
        head_height: row.name_height,
        idle_animation: row.idle_animation,
        see_through: row.see_through,
    })
}

/// Ported per-graphic NPC data using the default 0.3.x tables.
pub fn npc_graphic_info(graphic: i64) -> Option<NpcGraphicInfo> {
    let tables = eostudio_core::client_tables::defaults_03x_shared();
    npc_graphic_info_with(&tables, graphic)
}

/// Editor preview alpha for the special wraith graphics. The client picks
/// `random(40) + 24` (24..=63) for standing/walking (`K/TMainForm.cpp:
/// 2094-2100`) and blits attack branches opaque (`K/Gfx_global_npcs.cpp:
/// 86-96,103-110,153-165,176-187`); the preview uses the bright end of that
/// range so the translucent ghost stays readable in the compact previews.
pub const NPC_PREVIEW_TRANSLUCENT_ALPHA: u8 = 63;

/// Preview alpha for an NPC action: the special wraith graphics are drawn
/// translucent while standing or walking, as the client does, and opaque
/// otherwise. `None` means the client's default opaque blit.
pub fn npc_preview_alpha_with(
    tables: &ClientTables,
    graphic: i64,
    action: NpcAction,
) -> Option<u8> {
    if tables.npc(graphic).is_some_and(|row| row.see_through)
        && matches!(action, NpcAction::Stand | NpcAction::Walk)
    {
        Some(NPC_PREVIEW_TRANSLUCENT_ALPHA)
    } else {
        None
    }
}

/// Preview alpha using the default 0.3.x tables.
pub fn npc_preview_alpha(graphic: i64, action: NpcAction) -> Option<u8> {
    let tables = eostudio_core::client_tables::defaults_03x_shared();
    npc_preview_alpha_with(&tables, graphic, action)
}

/// Builds the sprites for one NPC for editor previews and map markers.
///
/// This is [`npc_sprites`] with two editor-only adjustments:
/// - If the selected frame is blank (all pure black, so the colour key makes
///   it invisible) but the graphic has a visible frame on the same sheet side,
///   the first visible frame is substituted. Some shipped NPC graphics (for
///   example Ancient Wraith, graphic 171, whose stand/walk resources are all
///   black and only attack frames have art) would otherwise vanish in every
///   preview and marker. This matches the representative-frame fallback used
///   by record icons and tooltips ([`npc_sprites`] itself stays faithful to
///   the client and does not substitute frames).
/// - The special wraith graphics default to the client's translucent alpha
///   ([`npc_preview_alpha`]) unless `alpha` overrides it.
pub fn npc_preview_sprites(
    graphic: i64,
    direction: Direction,
    action: NpcAction,
    frame: u8,
    anchor: (i32, i32),
    alpha: Option<u8>,
    source: &dyn BitmapSource,
) -> Vec<Sprite> {
    let tables = source.client_tables();
    let effective_alpha = alpha.or_else(|| npc_preview_alpha_with(&tables, graphic, action));
    let mut sprites = npc_sprites_with_tables(
        graphic,
        direction,
        action,
        frame,
        anchor,
        effective_alpha,
        source,
        &tables,
    );
    let Some(base) = standing_resource(graphic) else {
        return sprites;
    };
    let Some((width, height)) = source.size(BitmapRef::new(21, base)) else {
        return sprites;
    };
    let frame_size = (width, height);
    for sprite in &mut sprites {
        if frame_has_visible_pixels(source, sprite.src) {
            continue;
        }
        if let Some(resource) =
            first_visible_frame(graphic, direction.uses_front_sheet(), frame_size, source)
        {
            sprite.src = BitmapRef::new(21, resource);
        }
    }
    sprites
}

fn frame_has_visible_pixels(source: &dyn BitmapSource, bitmap: BitmapRef) -> bool {
    source.pixels(bitmap).is_some_and(|image| {
        image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
    })
}

/// First non-blank frame resource on one NPC sheet side, in frame-slot order
/// (`K/Gfx_mapnpcs.cpp:68-155`; `docs/rendering/actors.md` §1.1).
fn first_visible_frame(
    graphic: i64,
    front: bool,
    frame_size: (u32, u32),
    source: &dyn BitmapSource,
) -> Option<u32> {
    let base = standing_resource(graphic)?;
    for slot in 0..=8u8 {
        let offset = frame_resource_offset(slot, front)?;
        let Some(resource) = base.checked_add(offset) else {
            continue;
        };
        let bitmap = BitmapRef::new(21, resource);
        if source.size(bitmap) == Some(frame_size) && frame_has_visible_pixels(source, bitmap) {
            return Some(resource);
        }
    }
    None
}

/// Builds the sprites for one NPC (`docs/rendering/actors.md` §1).
///
/// `graphic` is the raw ENF `graphic_id`; valid values are `1..=240`, and
/// other values produce no sprites (`K/Sys_npcs.cpp:839-842`,
/// `docs/rendering/actors.md` §1.1). `anchor` is the tile's top-left origin in
/// view space (`docs/rendering/map.md` §2.2); the NPC anchor comes from
/// [`PlaceId::NpcAnchor`](eostudio_core::client_tables::PlaceId::NpcAnchor)
/// (`+31,+40` in 0.3.x, where both ground and NPC use `BlitClipped`; `+32,+40`
/// in 0.0.28, where NPCs blit straight; `K/TMainForm.cpp:2084-2085`,
/// `V/Gfx_npcs.cpp:66-67`, `docs/rendering/actors.md` §1.2).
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
    let tables = source.client_tables();
    npc_sprites_with_tables(
        graphic, direction, action, frame, anchor, alpha, source, &tables,
    )
}

#[allow(clippy::too_many_arguments)]
fn npc_sprites_with_tables(
    graphic: i64,
    direction: Direction,
    action: NpcAction,
    frame: u8,
    anchor: (i32, i32),
    alpha: Option<u8>,
    source: &dyn BitmapSource,
    tables: &ClientTables,
) -> Vec<Sprite> {
    let Some(base) = standing_resource(graphic) else {
        return Vec::new();
    };
    let Some(frame_size) = source.size(BitmapRef::new(21, base)) else {
        return Vec::new();
    };
    npc_sprites_with_size_and_tables(
        graphic, direction, action, frame, anchor, alpha, frame_size, tables,
    )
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
    let tables = eostudio_core::client_tables::defaults_03x_shared();
    npc_sprites_with_size_and_tables(
        graphic, direction, action, frame, anchor, alpha, frame_size, &tables,
    )
}

/// Builds the sprites for one NPC with explicit tables, frame size and anchor.
#[allow(clippy::too_many_arguments)]
pub fn npc_sprites_with_size_and_tables(
    graphic: i64,
    direction: Direction,
    action: NpcAction,
    frame: u8,
    anchor: (i32, i32),
    alpha: Option<u8>,
    frame_size: (u32, u32),
    tables: &ClientTables,
) -> Vec<Sprite> {
    let Some(base) = standing_resource(graphic) else {
        return Vec::new();
    };
    let Some(row) = tables.npc(graphic) else {
        return Vec::new();
    };

    let width = i32::try_from(frame_size.0).unwrap_or(i32::MAX);
    let height = i32::try_from(frame_size.1).unwrap_or(i32::MAX);
    let npc_anchor = tables.place(eostudio_core::client_tables::PlaceId::NpcAnchor);
    let npc_x = anchor.0.saturating_add(npc_anchor.x);
    let npc_y = anchor.1.saturating_add(npc_anchor.y);

    let mut left = npc_x.saturating_sub(width / 2);
    let mut top = npc_y.saturating_sub(height);
    let mirrored = direction.is_mirrored();
    // Table y is down-positive; a negative y lifts the sprite.
    top = top.saturating_add(row.y);
    if mirrored {
        left = left.saturating_sub(row.x);
    } else {
        left = left.saturating_add(row.x);
    }

    let slot: u8;
    let mut blend = alpha_blend(alpha);
    match action {
        NpcAction::Stand => {
            slot = if frame != 0 && row.idle_animation {
                1
            } else {
                0
            };
        }
        NpcAction::Walk => {
            let step = i32::from(frame.min(3));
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
                slot = if frame == 0 { 6 } else { 7 };
                if frame >= 1 {
                    if mirrored {
                        left = left.saturating_sub(row.attack_x);
                    } else {
                        left = left.saturating_add(row.attack_x);
                    }
                    if direction.is_front_side() {
                        top = top.saturating_add(row.attack_y);
                    } else {
                        top = top.saturating_sub(row.attack_y);
                    }
                }
                blend = Blend::Keyed;
            } else {
                slot = 0;
            }
        }
        NpcAction::AltAttack => {
            if frame <= 2 {
                slot = 8;
                blend = Blend::Keyed;
            } else {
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
