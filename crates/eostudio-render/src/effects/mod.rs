//! Items, icons, spell effects and emotes (M4 R4).
//!
//! Every rule here follows `docs/rendering/effects.md`, itself derived from
//! the 0.3.29K client in `../eo-verity/client/game-0.3.29k/`. Builders take
//! pixel coordinates in client view space (M4 Wave 2); map hooks pass the
//! tile's view-space origin from `docs/rendering/map.md` §2
//! (`(32*x - 32*y + scroll_x + 278, 16*x + 16*y + scroll_y + 134)`) so the
//! constants from the spec carry over unchanged.
//!
//! Pure resource-id and rectangle rules live in
//! [`eostudio_core::gfx_ids`] with their citations; this module composes them
//! into [`crate::Sprite`]s and [`crate::Scene`]s.

pub mod emotes;
pub mod icons;
pub mod items;
pub mod overlays;
pub mod spells;

pub use emotes::{
    emote_bubble_rect, emote_face_index, emote_face_rect, emote_first_frame, emote_sprites,
};
pub use icons::{
    IconBitmap, inventory_cells, inventory_icon, paperdoll_icon, record_icon_bitmap,
    record_icon_source_rect, spell_icon, spell_icon_at_frame,
};
pub use items::{
    GroundItem, ground_item_resource, ground_item_resource_with_tables, ground_item_sprites,
    ground_item_sprites_for_tile,
};
pub use overlays::{
    HUD_SHEET, HealthBarPose, HealthBarTarget, SWING_SHEET, health_bar_sprites, item_name_position,
    npc_balloon_position, npc_name_position, player_balloon_position, player_name_position,
    player_text_position, swing_effect_sprites,
};
pub use spells::{
    EffectAnchor, EffectFlags, EffectLayer, EffectWalkDirection, effect_flags, effect_flags_with,
    effect_layer_enabled, effect_layer_enabled_with, effect_preview_scene,
    effect_preview_scene_with_clock, effect_preview_start_frame, effect_preview_start_frame_with,
    effect_size, effect_sprites, effect_sprites_with_clock, walking_effect_offset,
};

/// Clamps an `i64` coordinate into `i32` without panicking on bad input.
pub(crate) fn clamp_i32(value: i64) -> i32 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests;
