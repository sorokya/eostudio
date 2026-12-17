//! Spell effects (`gfx024`, `docs/rendering/effects.md` §3 and §6).

use eostudio_core::gfx_ids;

use crate::clock::effect_timing;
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
    Actor((i32, i32)),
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
            Self::Tile(point) | Self::Actor(point) => point,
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

// MagicMapper constructor table `Sys_magicmap.cpp:10-111`, transcribed with
// the void-model names from `docs/rendering/effects.md` §3.2 (`base, blend,
// solid`). Only ids 0..=33 are initialised by the client; ids 34..=239 are
// uninitialised memory in the original (`Sys_magicmap.cpp:8-112`,
// `new MagicMapper()` at `TMainForm.cpp:414`). This port treats those ids as
// unsupported (no layers) rather than reading indeterminate values
// (`docs/rendering/effects.md` §3.2, §7 open question 2).
const EFFECT_FLAGS: [EffectFlags; 34] = [
    EffectFlags {
        base: true,
        blend: true,
        solid: true,
    }, // 0 None
    EffectFlags {
        base: false,
        blend: false,
        solid: true,
    }, // 1 Hearts
    EffectFlags {
        base: false,
        blend: true,
        solid: true,
    }, // 2 WarpDepart
    EffectFlags {
        base: false,
        blend: false,
        solid: true,
    }, // 3 WarpArrive
    EffectFlags {
        base: false,
        blend: false,
        solid: true,
    }, // 4 Confetti
    EffectFlags {
        base: false,
        blend: true,
        solid: true,
    }, // 5 Sparkles
    EffectFlags {
        base: true,
        blend: false,
        solid: false,
    }, // 6 Pentagram
    EffectFlags {
        base: true,
        blend: false,
        solid: false,
    }, // 7 LargePentagram
    EffectFlags {
        base: true,
        blend: false,
        solid: false,
    }, // 8 WaterSplash
    EffectFlags {
        base: false,
        blend: true,
        solid: true,
    }, // 9 Heal
    EffectFlags {
        base: false,
        blend: false,
        solid: true,
    }, // 10 SmallThunder
    EffectFlags {
        base: false,
        blend: false,
        solid: true,
    }, // 11 Twinkle
    EffectFlags {
        base: true,
        blend: true,
        solid: false,
    }, // 12 UltimaBlast
    EffectFlags {
        base: true,
        blend: true,
        solid: false,
    }, // 13 FireBall
    EffectFlags {
        base: false,
        blend: true,
        solid: true,
    }, // 14 MagicShield
    EffectFlags {
        base: true,
        blend: false,
        solid: true,
    }, // 15 RingFire
    EffectFlags {
        base: false,
        blend: true,
        solid: true,
    }, // 16 IceBlast
    EffectFlags {
        base: false,
        blend: false,
        solid: true,
    }, // 17 EnergyBall
    EffectFlags {
        base: true,
        blend: true,
        solid: true,
    }, // 18 Whirl
    EffectFlags {
        base: false,
        blend: true,
        solid: false,
    }, // 19 Aura
    EffectFlags {
        base: false,
        blend: false,
        solid: true,
    }, // 20 Boulders
    EffectFlags {
        base: true,
        blend: true,
        solid: false,
    }, // 21 Heaven
    EffectFlags {
        base: true,
        blend: true,
        solid: false,
    }, // 22 IceBall
    EffectFlags {
        base: true,
        blend: true,
        solid: false,
    }, // 23 DarkBeam
    EffectFlags {
        base: false,
        blend: false,
        solid: true,
    }, // 24 Vanish
    EffectFlags {
        base: true,
        blend: true,
        solid: false,
    }, // 25 DarkHand
    EffectFlags {
        base: true,
        blend: true,
        solid: false,
    }, // 26 DarkSkull
    EffectFlags {
        base: false,
        blend: false,
        solid: true,
    }, // 27 FireBlast
    EffectFlags {
        base: false,
        blend: false,
        solid: true,
    }, // 28 Tentacles
    EffectFlags {
        base: true,
        blend: false,
        solid: true,
    }, // 29 PowerWind
    EffectFlags {
        base: true,
        blend: false,
        solid: true,
    }, // 30 MagicWhirl
    EffectFlags {
        base: true,
        blend: true,
        solid: false,
    }, // 31 DarkBite
    EffectFlags {
        base: true,
        blend: true,
        solid: false,
    }, // 32 Shell
    EffectFlags {
        base: true,
        blend: true,
        solid: false,
    }, // 33 GreenFlame
];

/// The magic-mapper flags for a zero-based effect id `0..=33`.
///
/// Returns `None` for ids outside the constructor-initialised range; callers
/// treat those as unsupported effects (`docs/rendering/effects.md` §3.2).
pub const fn effect_flags(effect_id: u8) -> Option<EffectFlags> {
    if (effect_id as usize) < EFFECT_FLAGS.len() {
        Some(EFFECT_FLAGS[effect_id as usize])
    } else {
        None
    }
}

/// Whether `layer` is enabled for `effect_id` in the magic mapper.
pub const fn effect_layer_enabled(effect_id: u8, layer: EffectLayer) -> bool {
    match effect_flags(effect_id) {
        Some(flags) => flags.enabled(layer),
        None => false,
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
    let (_, width, height, _) = effect_geometry(effect_graphic, source)?;
    Some((width, height))
}

/// Resolves `(effect_id, wrapper_width, wrapper_height, raw_last_sheet_size)`
/// or `None` when unsupported/unloaded.
fn effect_geometry(
    effect_graphic: i64,
    source: &dyn BitmapSource,
) -> Option<(u8, u32, u32, (u32, u32))> {
    if effect_graphic <= 0 {
        return None;
    }
    let effect_id_i64 = effect_graphic - 1;
    let effect_id = u8::try_from(effect_id_i64).ok()?;
    let timing = effect_timing(effect_id)?;
    let flags = effect_flags(effect_id)?;
    let ids = gfx_ids::spell_effect_layers(effect_graphic)?;

    // LoadSurfaces loops layers 0,1,2 and aborts on the first enabled layer
    // whose bitmap fails to load (`Gfx_effect.cpp:79-85`). The last enabled
    // layer's dimensions are the shared sheet dimensions (`Gfx_effect.cpp:93-96`).
    let mut last_sheet = None;
    for layer in EffectLayer::ALL {
        if flags.enabled(layer) {
            let reference = bitmap_ref(ids, layer);
            let size = source.size(reference)?;
            last_sheet = Some(size);
        }
    }
    let (sheet_width, sheet_height) = last_sheet?;
    if timing.frames == 0 {
        return None;
    }
    let wrapper_width = sheet_width / u32::from(timing.frames);
    Some((
        effect_id,
        wrapper_width,
        sheet_height,
        (sheet_width, sheet_height),
    ))
}

/// Actor spell-specific position offsets from `docs/rendering/effects.md`
/// §3.4 (`TMainForm.cpp:1797-1824,1919-1946` for players and
/// `TMainForm.cpp:2045-2068,2144-2167` for NPCs).
///
/// The `Heaven` (21) and `DarkBeam` (23) `-114` offset is player-only in the
/// client (absent from the NPC blocks); this actor builder uses the player
/// table. Walking displacement and the player-only random frame flicker for
/// 19/21/23 are not included.
fn actor_effect_offset(effect_id: u8, frame: u32) -> (i32, i32) {
    let frame_i = clamp_i32(i64::from(frame));
    let mut x = 0i32;
    let mut y = 0i32;
    match effect_id {
        // FireBall (13), Boulders (20), IceBall (22): y -= 160 - 30 * frame.
        13 | 20 | 22 => {
            y -= 160i32.saturating_sub(30i32.saturating_mul(frame_i));
        }
        // EnergyBall (17): y -= 10 * frame.
        17 => {
            y -= 10i32.saturating_mul(frame_i);
        }
        // Aura (19): y -= 12.
        19 => y -= 12,
        // Heaven (21), DarkBeam (23): player-only y -= 114.
        21 | 23 => y -= 114,
        // GreenFlame (33): y -= 44.
        33 => y -= 44,
        // Whirl (18): y -= 10, then frame-specific nudges.
        18 => {
            y -= 10;
            match frame {
                0 => x -= 20,
                1 => y += 14,
                2 => x += 20,
                3 => y -= 14,
                _ => {}
            }
        }
        _ => {}
    }
    (x, y)
}

/// Initial frame for a compact effect preview.
///
/// Falling actor effects — FireBall (13), Boulders (20) and IceBall (22) —
/// start 160 px above the target (`y -= 160 - 30 * frame`;
/// `TMainForm.cpp:1797-1804,2045-2052`, `docs/rendering/effects.md` §3.4).
/// That is above a compact preview viewport, so the preview starts on the
/// last frame (near the target) where the effect is visible immediately; the
/// animation still cycles through every frame.
pub fn effect_preview_start_frame(effect_graphic: i64) -> u32 {
    let Ok(effect_id) = u8::try_from(effect_graphic - 1) else {
        return 0;
    };
    if !matches!(effect_id, 13 | 20 | 22) {
        return 0;
    }
    effect_timing(effect_id).map_or(0, |timing| u32::from(timing.frames.saturating_sub(1)))
}

/// Builds the sprite for one layer of a spell effect, if that layer exists
/// for this effect and anchor.
///
/// `effect_graphic` is the raw ESF `graphic_id` (`SkillValue::graphic`,
/// `Skillvalues.cpp:165`). The effect id is `graphic - 1` and the three
/// candidate resources are `3*(graphic-1)+101 + k` = `3*graphic+98+k`
/// (`Packetproces.cpp:1722,1749,1774,1946,2076,2132`; `Gfx_mapeffects.cpp:60`;
/// `Gfx_effect.cpp:72`; `docs/rendering/effects.md` §3.1).
///
/// The frame crop uses the sheet dimensions of the last enabled layer for all
/// layers, with `frame_width = sheet_width / frame_count` when `sheet_width >
/// 80` and the whole sheet otherwise (`gfx_ids::effect_frame_rect`,
/// `Gfx_effect.cpp:39-62,93-96`). Destination is the effect anchor minus half
/// the wrapper size `(W/F, H)` (`TMainForm.cpp:1768-1773,1890-1895,2012-2017,2115-2120,2209-2214`).
///
/// Layer blending: [`EffectLayer::Behind`] and [`EffectLayer::Front`] use
/// [`Blend::Keyed`]; [`EffectLayer::Blend`] uses [`Blend::Half`]
/// (`TMainForm.cpp:1956-1982,2168-2184`; `docs/rendering/effects.md` §3.5).
///
/// For [`EffectAnchor::Tile`], [`EffectLayer::Behind`] always returns empty
/// because the map-effect draw block ignores `has_base_layer`
/// (`TMainForm.cpp:2215-2232`; `docs/rendering/effects.md` §3.2).
pub fn effect_sprites(
    effect_graphic: i64,
    frame: u32,
    anchor: EffectAnchor,
    layer: EffectLayer,
    source: &dyn BitmapSource,
) -> Vec<Sprite> {
    let Some((effect_id, wrapper_width, wrapper_height, (sheet_width, sheet_height))) =
        effect_geometry(effect_graphic, source)
    else {
        return Vec::new();
    };
    let Some(flags) = effect_flags(effect_id) else {
        return Vec::new();
    };
    if !flags.enabled(layer) {
        return Vec::new();
    }
    if matches!(anchor, EffectAnchor::Tile(_)) && layer == EffectLayer::Behind {
        // MapEffect only draws blend and solid layers (`TMainForm.cpp:2215-2232`).
        return Vec::new();
    }
    let Some(ids) = gfx_ids::spell_effect_layers(effect_graphic) else {
        return Vec::new();
    };
    let Some(timing) = effect_timing(effect_id) else {
        return Vec::new();
    };
    let Some(frame_rect) =
        gfx_ids::effect_frame_rect(sheet_width, sheet_height, u32::from(timing.frames), frame)
    else {
        return Vec::new();
    };
    let mut effect_anchor_x = i64::from(anchor.tile_origin().0) + 31;
    let mut effect_anchor_y = i64::from(anchor.tile_origin().1) - 14;
    if matches!(anchor, EffectAnchor::Actor(_)) {
        let (dx, dy) = actor_effect_offset(effect_id, frame);
        effect_anchor_x += i64::from(dx);
        effect_anchor_y += i64::from(dy);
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
/// `width` × `height` view, drawn Behind, then Blend, then Front.
///
/// A stationary actor-sized placeholder is implied at the centre; no actor
/// bitmap is drawn here because the scene builder only emits sprites from
/// `source`. The anchor passed to [`effect_sprites`] is the tile origin that
/// places the effect anchor at `(width/2, height/2)`.
pub fn effect_preview_scene(
    effect_graphic: i64,
    frame: u32,
    width: u32,
    height: u32,
    source: &dyn BitmapSource,
) -> Scene {
    let tile_anchor = (
        clamp_i32(i64::from(width / 2) - 31),
        clamp_i32(i64::from(height / 2) + 14),
    );
    let mut scene = Scene::new();
    for layer in EffectLayer::ALL {
        scene.sprites.extend(effect_sprites(
            effect_graphic,
            frame,
            EffectAnchor::Actor(tile_anchor),
            layer,
            source,
        ));
    }
    scene
}
