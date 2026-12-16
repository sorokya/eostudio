//! Emote bubbles and face cells (`docs/rendering/effects.md` §4.1).

use crate::types::{BitmapRef, Blend, IRect, Sprite};

use super::clamp_i32;

/// The emote sheet (`InterfaceBitmap_EmoteSheet = 138`) in `gfx002`
/// (`Gfxprotection.h:51-52,141`, `Gfxprotection.cpp:626-647`).
pub const EMOTE_SHEET: BitmapRef = BitmapRef::new(2, 138);

/// Width and height of one emote bubble frame (`GetWideIconRect`,
/// `Gfx_interface.cpp:1056-1065`).
pub const EMOTE_FRAME_SIZE: u32 = 50;

/// The client's fixed `emote_first_frame` table for emote ids `1..=15`
/// (`Sys_players.cpp:2624-2662`; `docs/rendering/effects.md` §4.1).
///
/// The values are in the client's non-monotonic assignment order, not id
/// order: `1 -> 1, 3 -> 5, 6 -> 9, 5 -> 13, 8 -> 17, 4 -> 21, 7 -> 25,
/// 2 -> 29, 10 -> 33, 9 -> 37, 11 -> 41, 12 -> 45, 13 -> 49, 14 -> 53,
/// 15 -> 57`.
pub const fn emote_first_frame(emote: u8) -> Option<u32> {
    let first = match emote {
        1 => 1,
        3 => 5,
        6 => 9,
        5 => 13,
        8 => 17,
        4 => 21,
        7 => 25,
        2 => 29,
        10 => 33,
        9 => 37,
        11 => 41,
        12 => 45,
        13 => 49,
        14 => 53,
        15 => 57,
        _ => return None,
    };
    Some(first)
}

/// Zero-based cell index into the 143x14 `emote_strip` face sheet for an
/// emote id.
///
/// The client uses `emote_id - 1`, except that emote 14 is remapped to 11
/// before the lookup (`Sys_players.cpp:2626-2628,2662`;
/// `docs/rendering/effects.md` §4.1). The strip has only 11 cells, so ids
/// 12, 13 and 15 address cells `>= 11` outside it (open question 4 in the
/// spec); this helper still returns the client's index so callers can clip or
/// handle it explicitly.
pub const fn emote_face_index(emote: u8) -> Option<u32> {
    let remapped = if emote == 14 { 11 } else { emote };
    if remapped == 0 || remapped > 15 {
        None
    } else {
        Some(remapped as u32 - 1)
    }
}

/// Source rectangle of the 50x50 bubble frame for `emote` and bubble frame
/// index `frame` (0..=3), before the visibility schedule is applied.
///
/// `GetWideIconRect(emote_first_frame + frame - 1)` gives
/// `(50 * index, 0, 50, 50)` (`Sys_player.cpp:274-293`;
/// `Gfx_interface.cpp:1056-1065`; `docs/rendering/effects.md` §4.1).
pub fn emote_bubble_rect(emote: u8, frame: u32) -> Option<IRect> {
    let first = emote_first_frame(emote)?;
    let index = first.checked_add(frame)?.checked_sub(1)?;
    let left = index.checked_mul(EMOTE_FRAME_SIZE)?;
    Some(IRect::new(
        clamp_i32(i64::from(left)),
        0,
        EMOTE_FRAME_SIZE as i32,
        EMOTE_FRAME_SIZE as i32,
    ))
}

/// Source rectangle of the 13x14 face overlay cell in the 143x14 emote strip.
///
/// `GetEmoteFaceRect(index)` returns `(13*index, 0, 13, 14)`
/// (`Gfx_player.cpp:226-235`; `docs/rendering/effects.md` §4.1).
pub fn emote_face_rect(emote: u8) -> Option<IRect> {
    let index = emote_face_index(emote)?;
    let left = index.checked_mul(13)?;
    Some(IRect::new(clamp_i32(i64::from(left)), 0, 13, 14))
}

/// Sprites for one visible frame of an emote bubble over an actor.
///
/// `actor_anchor` is the actor tile's origin in client view space
/// (`docs/rendering/map.md` §2). `Player::DrawEmote` places the bubble at
/// `(32*x - 32*y + scroll_x + 306 - 22, 16*x + 16*y + scroll_y + 90 - 48)` =
/// tile origin `+ (6, -92)` (`Sys_player.cpp:274-293`;
/// `docs/rendering/effects.md` §4.1).
///
/// `frame` is the client's `emote_frame` (`0..=3`). The visibility schedule
/// (`Sys_players.cpp:60-82`) draws only frames 0, 1 and 2, with alpha 170,
/// 150 and 130 respectively; frame 3 and later draw nothing. Walking/jumping
/// `GetAnimatedPosition` displacement and the on-character face overlay are
/// not part of this bubble sprite.
pub fn emote_sprites(emote: u8, frame: u32, actor_anchor: (i32, i32)) -> Vec<Sprite> {
    let alpha = match frame {
        0 => 170,
        1 => 150,
        2 => 130,
        _ => return Vec::new(),
    };
    let Some(src_rect) = emote_bubble_rect(emote, frame) else {
        return Vec::new();
    };
    let dst = (
        clamp_i32(i64::from(actor_anchor.0) + 6),
        clamp_i32(i64::from(actor_anchor.1) - 92),
    );
    vec![Sprite {
        src: EMOTE_SHEET,
        src_rect: Some(src_rect),
        dst,
        flip_x: false,
        blend: Blend::Alpha(alpha),
    }]
}
