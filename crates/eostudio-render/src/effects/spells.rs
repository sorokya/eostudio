//! Spell effects (`gfx024`, `docs/rendering/effects.md` §3 and §6).

use eostudio_core::client_tables::{ClientTables, PlaceId};
use eostudio_core::gfx_ids;

use crate::clock::Clock;
use crate::types::{BitmapRef, BitmapSource, Blend, IRect, Scene, Sprite};

use super::clamp_i32;

/// The three layer slots of an effect resource block
/// (`Gfx_effect.h:11-16`, `Gfx_effect.cpp:86-101`;
/// `docs/rendering/effects.md` §3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectLayer {
    /// `layer0` base, `+0` resource offset: opaque keyed, drawn behind the
    /// actor.
    Behind,
    /// `layer1` blend, `+1`: half-blended, drawn in front of the actor.
    Blend,
    /// `layer2` solid, `+2`: opaque keyed, drawn in front of the actor.
    Front,
}

impl EffectLayer {
    /// All three layers in client draw order: behind, blend, front.
    pub const ALL: [Self; 3] = [Self::Behind, Self::Blend, Self::Front];

    /// Resource offset within an effect's three-resource block.
    pub const fn resource_offset(self) -> u32 {
        match self {
            Self::Behind => 0,
            Self::Blend => 1,
            Self::Front => 2,
        }
    }
}

/// Where an effect is anchored.
///
/// Both variants carry the **tile origin in client view space** from
/// `docs/rendering/map.md` §2:
/// `(32*x - 32*y + scroll_x + 278, 16*x + 16*y + scroll_y + 134)`.
/// The client's effect anchor is `tile_origin + (31, -14)` (`+309/+120`
/// against the scroll-relative tile formula, `TMainForm.cpp:1768-1773,2012-2017,2209-2214`;
/// `docs/rendering/effects.md` §3.4).
///
/// - [`EffectAnchor::Tile`] is a map/tile effect. The map renderer never draws
///   its base layer (`layer0`), even when the mapper enables it
///   (`TMainForm.cpp:2215-2232`; `docs/rendering/effects.md` §3.2).
/// - [`EffectAnchor::Actor`] is an effect attached to a stationary actor. It
///   allows all enabled layers in behind/blend/front order and applies the
///   actor spell-specific position offsets (`TMainForm.cpp:1797-1824,1919-1946`;
///   `docs/rendering/effects.md` §3.4). For a walking actor, shift the anchor
///   (or the resulting sprites' `dst`) by [`walking_effect_offset`]; the
///   player-only random flicker for ids 19/21/23 is intentionally not
///   reproduced by this deterministic scene builder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectAnchor {
    Tile((i32, i32)),
    /// Character (player) actor effect.
    Actor((i32, i32)),
    /// NPC actor effect; effects 21 and 23 do not get the character lift.
    Npc((i32, i32)),
}

/// The four walking directions for [`walking_effect_offset`] (same values as
/// the client's `FacingDirection`: Down=0, Left=1, Up=2, Right=3,
/// `Sys_player.h:18-25`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectWalkDirection {
    Down,
    Left,
    Up,
    Right,
}

/// Walking displacement added to an actor effect rectangle
/// (`docs/rendering/effects.md` §3.4; `TMainForm.cpp:1774-1796,1896-1918,
/// 2018-2044,2121-2143`).
///
/// Returns `(dx, dy)` for the actor's `walk_frame` and direction. The same
/// displacement applies to both the behind and front effect layers.
pub const fn walking_effect_offset(direction: EffectWalkDirection, walk_frame: u8) -> (i32, i32) {
    let wf = walk_frame as i32;
    match direction {
        EffectWalkDirection::Left => (32 - (8 * wf + 8), 16 - (4 * wf + 4)),
        EffectWalkDirection::Up => (8 * wf - 24, 16 - (4 * wf + 4)),
        EffectWalkDirection::Right => (8 * wf - 24, 4 * wf - 12),
        EffectWalkDirection::Down => (32 - (8 * wf + 8), 4 * wf - 12),
    }
}

impl EffectAnchor {
    const fn tile_origin(self) -> (i32, i32) {
        match self {
            Self::Tile(point) | Self::Actor(point) | Self::Npc(point) => point,
        }
    }
}

/// Per-layer availability flags of one magic-mapper entry
/// (`Sys_magicmap.cpp:8-112`; `docs/rendering/effects.md` §3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectFlags {
    pub base: bool,
    pub blend: bool,
    pub solid: bool,
}

impl EffectFlags {
    /// Whether `layer` is loaded and drawn for this effect.
    pub const fn enabled(self, layer: EffectLayer) -> bool {
        match layer {
            EffectLayer::Behind => self.base,
            EffectLayer::Blend => self.blend,
            EffectLayer::Front => self.solid,
        }
    }
}

/// The magic-mapper flags for a zero-based effect id from the default tables.
pub fn effect_flags_with(tables: &ClientTables, effect_id: u8) -> Option<EffectFlags> {
    let row = tables.effect(effect_id)?;
    if row.id == 0 || (!row.behind && !row.blend && !row.front) {
        return None;
    }
    Some(EffectFlags {
        base: row.behind,
        blend: row.blend,
        solid: row.front,
    })
}

/// The magic-mapper flags for a zero-based effect id using the default 0.3.x table.
pub fn effect_flags(effect_id: u8) -> Option<EffectFlags> {
    let tables = eostudio_core::client_tables::defaults_03x_shared();
    effect_flags_with(&tables, effect_id)
}

/// Whether `layer` is enabled for `effect_id` in the magic mapper.
pub fn effect_layer_enabled_with(tables: &ClientTables, effect_id: u8, layer: EffectLayer) -> bool {
    match effect_flags_with(tables, effect_id) {
        Some(flags) => flags.enabled(layer),
        None => false,
    }
}

/// Whether `layer` is enabled for `effect_id` in the default magic mapper.
pub const fn effect_layer_enabled(effect_id: u8, layer: EffectLayer) -> bool {
    // Kept const for existing callers; the renderer uses the table directly.
    let (base, blend, solid) = match effect_id {
        0 | 18 => (true, true, true),
        1 | 3 | 4 | 10 | 11 | 20 | 24 | 27 | 28 => (false, false, true),
        2 | 5 | 9 | 14 | 16 | 19 => (false, true, true),
        6 | 7 | 8 => (true, false, false),
        12 | 13 | 21 | 22 | 23 | 25 | 26 | 31 | 32 | 33 => (true, true, false),
        15 | 29 | 30 => (true, false, true),
        17 => (false, false, true),
        _ => return false,
    };
    match layer {
        EffectLayer::Behind => base,
        EffectLayer::Blend => blend,
        EffectLayer::Front => solid,
    }
}

fn bitmap_ref(ids: [u32; 3], layer: EffectLayer) -> BitmapRef {
    BitmapRef::new(24, ids[layer.resource_offset() as usize])
}

/// Last enabled layer dimensions and wrapper size `(W / F, H)` for an effect,
/// or `None` when the record has no effect, an unsupported mapper id, or any
/// enabled layer bitmap is missing.
///
/// `LoadSurfaces` loads enabled layers `0,1,2` in order and keeps the last
/// enabled layer's `sheet_width`/`sheet_height` for every layer's frame crop
/// (`Gfx_effect.cpp:39-62,93-96`), then divides width by the frame count once
/// for the wrapper/centering size (`Gfx_effect.cpp:85,108-110`;
/// `Gfx_mapeffects.cpp:60-62`). If any enabled layer fails to load the whole
/// effect load aborts (`Gfx_effect.cpp:83-84`; `docs/rendering/effects.md`
/// §3.2). The returned `(width, height)` is the post-division wrapper size;
/// the raw last-layer sheet size is also needed for cropping and is computed
/// internally.
pub fn effect_size(effect_graphic: i64, source: &dyn BitmapSource) -> Option<(u32, u32)> {
    let tables = source.client_tables();
    let (_, width, height, _) = effect_geometry(effect_graphic, source, &tables)?;
    Some((width, height))
}

/// Resolves `(effect_id, wrapper_width, wrapper_height, raw_last_sheet_size)`
/// or `None` when unsupported/unloaded.
fn effect_geometry(
    effect_graphic: i64,
    source: &dyn BitmapSource,
    tables: &ClientTables,
) -> Option<(u8, u32, u32, (u32, u32))> {
    if effect_graphic <= 0 {
        return None;
    }
    let effect_id = u8::try_from(effect_graphic - 1).ok()?;
    let row = tables.effect(effect_id)?;
    if row.id == 0 {
        return None;
    }
    let flags = EffectFlags {
        base: row.behind,
        blend: row.blend,
        solid: row.front,
    };
    let ids = gfx_ids::spell_effect_layers(effect_graphic)?;
    let mut last_sheet = None;
    for layer in EffectLayer::ALL {
        if flags.enabled(layer) {
            let reference = bitmap_ref(ids, layer);
            let size = source.size(reference)?;
            last_sheet = Some(size);
        }
    }
    let (sheet_width, sheet_height) = last_sheet?;
    if row.frames == 0 {
        return None;
    }
    let wrapper_width = sheet_width / row.frames;
    Some((
        effect_id,
        wrapper_width,
        sheet_height,
        (sheet_width, sheet_height),
    ))
}

/// Initial frame for a compact effect preview.
///
/// Falling actor effects — FireBall (13), Boulders (20) and IceBall (22) —
/// start 160 px above the target (`y -= 160 - 30 * frame`;
/// `TMainForm.cpp:1797-1804,2045-2052`, `docs/rendering/effects.md` §3.4).
/// That is above a compact preview viewport, so the preview starts on the
/// last frame (near the target) where the effect is visible immediately; the
/// animation still cycles through every frame.
pub fn effect_preview_start_frame_with(tables: &ClientTables, effect_graphic: i64) -> u32 {
    let Ok(effect_id) = u8::try_from(effect_graphic - 1) else {
        return 0;
    };
    if !matches!(effect_id, 13 | 20 | 22) {
        return 0;
    }
    tables
        .effect(effect_id)
        .filter(|row| row.id != 0)
        .map_or(0, |row| row.frames.saturating_sub(1))
}

/// Initial preview frame using the default 0.3.x tables.
pub fn effect_preview_start_frame(effect_graphic: i64) -> u32 {
    let tables = eostudio_core::client_tables::defaults_03x_shared();
    effect_preview_start_frame_with(&tables, effect_graphic)
}

/// Builds the sprite for one layer of a spell effect, if that layer exists
/// for this effect and anchor.
///
/// `effect_graphic` is the raw ESF `graphic_id`; the effect id is
/// `graphic - 1`. All tables, layer flags, frame/loop counts and positions come
/// from `source.client_tables()`.
pub fn effect_sprites(
    effect_graphic: i64,
    frame: u32,
    anchor: EffectAnchor,
    layer: EffectLayer,
    source: &dyn BitmapSource,
) -> Vec<Sprite> {
    let tables = source.client_tables();
    effect_sprites_with_tables(effect_graphic, frame, anchor, layer, source, &tables, None)
}

/// Like [`effect_sprites`], with the client's deterministic flicker clock for
/// player-only flicker effects (19, 21, 23).
pub fn effect_sprites_with_clock(
    effect_graphic: i64,
    frame: u32,
    anchor: EffectAnchor,
    layer: EffectLayer,
    source: &dyn BitmapSource,
    clock: Clock,
) -> Vec<Sprite> {
    let tables = source.client_tables();
    effect_sprites_with_tables(
        effect_graphic,
        frame,
        anchor,
        layer,
        source,
        &tables,
        Some(clock),
    )
}

#[allow(clippy::too_many_arguments)]
fn effect_sprites_with_tables(
    effect_graphic: i64,
    frame: u32,
    anchor: EffectAnchor,
    layer: EffectLayer,
    source: &dyn BitmapSource,
    tables: &ClientTables,
    clock: Option<Clock>,
) -> Vec<Sprite> {
    let Some((effect_id, wrapper_width, wrapper_height, (sheet_width, sheet_height))) =
        effect_geometry(effect_graphic, source, tables)
    else {
        return Vec::new();
    };
    let Some(row) = tables.effect(effect_id) else {
        return Vec::new();
    };
    let flags = EffectFlags {
        base: row.behind,
        blend: row.blend,
        solid: row.front,
    };
    if !flags.enabled(layer) {
        return Vec::new();
    }
    if matches!(anchor, EffectAnchor::Tile(_)) && layer == EffectLayer::Behind {
        return Vec::new();
    }
    let Some(ids) = gfx_ids::spell_effect_layers(effect_graphic) else {
        return Vec::new();
    };
    if row.frames == 0 {
        return Vec::new();
    }
    let mut draw_frame = frame;
    let character_actor = matches!(anchor, EffectAnchor::Actor(_));
    if row.flicker && character_actor {
        if let Some(clock) = clock {
            let passes = clock.animate_passes();
            match layer {
                EffectLayer::Behind => {
                    // Client: random(2) + 3 while loops remain.
                    draw_frame = 3 + (passes % 2) as u32;
                }
                EffectLayer::Blend => {
                    // Client: flicker_roll = random(2); only draws when > 0.
                    if (passes + u64::from(effect_id)) % 2 == 0 {
                        return Vec::new();
                    }
                    draw_frame = if effect_id == 23 {
                        3 + ((passes / 2) % 2) as u32
                    } else {
                        4
                    };
                }
                EffectLayer::Front => return Vec::new(),
            }
        }
    }
    let Some(frame_rect) =
        gfx_ids::effect_frame_rect(sheet_width, sheet_height, row.frames, draw_frame)
    else {
        return Vec::new();
    };
    let anchor_place = tables.place(PlaceId::EffectAnchor);
    let mut effect_anchor_x = i64::from(anchor.tile_origin().0) + i64::from(anchor_place.x);
    let mut effect_anchor_y = i64::from(anchor.tile_origin().1) + i64::from(anchor_place.y);
    if !matches!(anchor, EffectAnchor::Tile(_)) {
        let offsets = if matches!(anchor, EffectAnchor::Npc(_)) {
            &row.npc_offsets
        } else {
            &row.character_offsets
        };
        let offset = offsets.get(frame as usize).copied().unwrap_or_default();
        effect_anchor_x += i64::from(offset.x);
        effect_anchor_y += i64::from(offset.y);
    }
    let dst = (
        clamp_i32(effect_anchor_x - i64::from(wrapper_width / 2)),
        clamp_i32(effect_anchor_y - i64::from(wrapper_height / 2)),
    );
    let src_rect = Some(IRect::new(
        frame_rect.x as i32,
        frame_rect.y as i32,
        frame_rect.width as i32,
        frame_rect.height as i32,
    ));
    let blend = match layer {
        EffectLayer::Blend => Blend::Half,
        EffectLayer::Behind | EffectLayer::Front => Blend::Keyed,
    };
    vec![Sprite {
        src: bitmap_ref(ids, layer),
        src_rect,
        dst,
        flip_x: false,
        blend,
    }]
}

/// Preview scene for the spell record editor: the effect centred in a
/// `width` x `height` view, drawn Behind, then Blend, then Front.
pub fn effect_preview_scene(
    effect_graphic: i64,
    frame: u32,
    width: u32,
    height: u32,
    source: &dyn BitmapSource,
) -> Scene {
    effect_preview_scene_with_clock(effect_graphic, frame, width, height, source, None)
}

/// Preview scene with an optional flicker clock.
pub fn effect_preview_scene_with_clock(
    effect_graphic: i64,
    frame: u32,
    width: u32,
    height: u32,
    source: &dyn BitmapSource,
    clock: Option<Clock>,
) -> Scene {
    let tables = source.client_tables();
    let anchor_place = tables.place(PlaceId::EffectAnchor);
    let tile_anchor = (
        clamp_i32(i64::from(width / 2) - i64::from(anchor_place.x)),
        clamp_i32(i64::from(height / 2) - i64::from(anchor_place.y)),
    );
    let mut scene = Scene::new();
    let anchor = EffectAnchor::Actor(tile_anchor);
    for layer in EffectLayer::ALL {
        scene.sprites.extend(effect_sprites_with_tables(
            effect_graphic,
            frame,
            anchor,
            layer,
            source,
            &tables,
            clock,
        ));
    }
    scene
}
