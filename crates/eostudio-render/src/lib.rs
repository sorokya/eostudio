//! Client-faithful renderer core (M4 R1a).
//!
//! This crate implements the shared scene model, the client's 6 ms animation
//! clock and an exact CPU reference rasteriser for the 0.3.29K client's blend
//! formulas. GPU rendering lives behind a later `wgpu` feature; the core stays
//! wasm-clean: no threads, no direct filesystem access and no wall-clock reads.
//!
//! Sources for the rules reproduced here are in `docs/rendering/map.md`,
//! `docs/rendering/actors.md` and `docs/rendering/effects.md` (derived from
//! `../eo-verity/client/game-0.3.29k`).

pub mod actors;
pub mod clock;
pub mod effects;
#[cfg(feature = "gpu")]
pub mod gpu;
pub mod gui;
pub mod map;
pub mod raster;
pub mod types;

#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use actors::{
    ActorPreview, Appearance, CharacterAction, CharacterLayer, Direction, DollGraphic, EquipSlot,
    Equipment, Gender, NPC_PREVIEW_TRANSLUCENT_ALPHA, NpcAction, NpcGraphicInfo,
    PLAYER_FRAME_HEIGHT, PLAYER_FRAME_WIDTH, character_frame_for, character_layer_plan,
    character_scene, character_sprites, character_sprites_with_blend, doll_from_item,
    npc_frame_for, npc_frame_for_with, npc_graphic_info, npc_graphic_info_with, npc_preview_alpha,
    npc_preview_alpha_with, npc_preview_sprites, npc_scene, npc_sprites, npc_sprites_with_size,
    npc_sprites_with_size_and_tables,
};
pub use clock::{Clock, EffectTiming, effect_timing, effect_timing_with};
pub use effects::{effect_preview_start_frame, effect_preview_start_frame_with};
pub use map::{
    EditorOverlayKind, MapHooks, MapRenderOptions, map_scene, map_view_origin,
    tile_diamond_contains, tile_to_view, view_to_tile,
};
pub use raster::{RasterStats, rasterise, rasterise_with_stats};
pub use types::{
    BitmapRef, BitmapSource, Blend, CHARACTER_CELL_GFX, CLIENT_CLEAR, Camera, ComposeCache,
    ComposeLayer, IRect, Line, Rgba8, Scene, Sprite,
};

#[cfg(test)]
mod client_tables_render;
#[cfg(test)]
mod tests;
