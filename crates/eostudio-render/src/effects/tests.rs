//! Unit tests and real-data contact sheets for R4 (`docs/rendering/effects.md`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use eostudio_core::gfx_ids;
use eostudio_core::project::{Fs, NativeFs, Project};
use eostudio_core::record::Value;
use eostudio_egf::bitmap::Rgba8Image;
use eostudio_egf::png::encode_png;
use eostudio_formats::client::{self, ClientFile};
use eostudio_formats::vanilla::{self, VanillaFile};

use crate::clock::{Clock, effect_timing};
use crate::raster::rasterise_with_stats;
use crate::testing::{MemoryBitmapSource, ProjectBitmapSource, assert_local_golden};
use crate::types::{BitmapRef, BitmapSource, Blend, Camera, IRect, Rgba8, Scene, Sprite};

use super::*;

fn solid(width: u32, height: u32, color: [u8; 4]) -> Rgba8 {
    Rgba8::filled(width, height, color)
}

fn effect_source(ids: &[(u32, u32, u32)]) -> MemoryBitmapSource {
    let mut source = MemoryBitmapSource::new();
    for &(id, width, height) in ids {
        source.insert(
            BitmapRef::new(24, id),
            solid(width, height, [200, 100, 50, 255]),
        );
    }
    source
}

#[test]
fn gold_thresholds_follow_the_amount_table() {
    assert_eq!(gfx_ids::gold_pile_graphic(i64::MIN), 134);
    assert_eq!(gfx_ids::gold_pile_graphic(0), 134);
    assert_eq!(gfx_ids::gold_pile_graphic(1), 134);
    assert_eq!(gfx_ids::gold_pile_graphic(2), 135);
    assert_eq!(gfx_ids::gold_pile_graphic(99), 135);
    assert_eq!(gfx_ids::gold_pile_graphic(100), 136);
    assert_eq!(gfx_ids::gold_pile_graphic(9999), 136);
    assert_eq!(gfx_ids::gold_pile_graphic(10000), 137);
    assert_eq!(gfx_ids::gold_pile_graphic(99999), 137);
    assert_eq!(gfx_ids::gold_pile_graphic(100000), 138);
    assert_eq!(gfx_ids::gold_pile_graphic(i64::MAX), 138);

    assert_eq!(gfx_ids::gold_ground_graphic(1), 369);
    assert_eq!(gfx_ids::gold_ground_graphic(10), 371);
    assert_eq!(gfx_ids::gold_ground_graphic(100), 373);
    assert_eq!(gfx_ids::gold_ground_graphic(1000), 373);
    assert_eq!(gfx_ids::gold_ground_graphic(10000), 375);
    assert_eq!(gfx_ids::gold_ground_graphic(100000), 377);
}

#[test]
fn item_grid_span_matches_the_client_formula() {
    let expected = [
        (1, 1),
        (1, 2),
        (1, 3),
        (1, 4),
        (2, 1),
        (2, 2),
        (2, 3),
        (2, 4),
    ];
    for (size, span) in expected.into_iter().enumerate() {
        assert_eq!(gfx_ids::item_grid_span(size as u8), span);
        assert_eq!(inventory_cells(size as u8), span);
    }
}

#[test]
fn ground_item_anchor_and_gold_override() {
    let mut source = MemoryBitmapSource::new();
    source.insert(BitmapRef::new(23, 169), solid(20, 10, [1, 2, 3, 255]));
    source.insert(BitmapRef::new(23, 371), solid(20, 37, [1, 2, 3, 255]));

    // Raw graphic 35 is item_ground_graphic 2*35+99 = 169.
    let sprites = ground_item_sprites(&source, 35, 1, false, (278, 134));
    assert_eq!(sprites.len(), 1);
    assert_eq!(sprites[0].src, BitmapRef::new(23, 169));
    assert_eq!(
        sprites[0].dst,
        (278 + 32 - 10, 134 + 16 - 5),
        "item anchored on tile center by integer halved size"
    );
    assert_eq!(sprites[0].src_rect, None);
    assert_eq!(sprites[0].blend, Blend::Keyed);
    assert!(!sprites[0].flip_x);

    // Gold overrides the raw graphic from amount and uses the gold resource.
    let gold = ground_item_sprites(&source, 35, 10, true, (278, 134));
    assert_eq!(gold.len(), 1);
    assert_eq!(gold[0].src, BitmapRef::new(23, 371));
    assert_eq!(gold[0].dst, (278 + 32 - 10, 134 + 16 - 18));

    // The raw graphic >= 1 guard runs before the gold override
    // (`TMainForm.cpp:1660-1674`).
    assert!(ground_item_sprites(&source, 0, 100, true, (0, 0)).is_empty());
    assert!(ground_item_sprites(&source, 0, 1, false, (0, 0)).is_empty());
    assert!(ground_item_sprites(&source, -3, 1, false, (0, 0)).is_empty());
}

#[test]
fn ground_items_on_one_tile_keep_insertion_order() {
    let mut source = MemoryBitmapSource::new();
    source.insert(BitmapRef::new(23, 169), solid(20, 10, [1, 2, 3, 255]));
    source.insert(BitmapRef::new(23, 175), solid(30, 12, [4, 5, 6, 255]));
    let items = [
        GroundItem {
            item_graphic: 35,
            amount: 1,
            is_gold: false,
        },
        GroundItem {
            item_graphic: 38,
            amount: 1,
            is_gold: false,
        },
    ];
    let sprites = ground_item_sprites_for_tile(&source, &items, (100, 200));
    assert_eq!(sprites.len(), 2);
    assert_eq!(sprites[0].src.id, 169);
    assert_eq!(sprites[1].src.id, 175);
    assert_eq!(sprites[0].dst, (100 + 32 - 10, 200 + 16 - 5));
    assert_eq!(sprites[1].dst, (100 + 32 - 15, 200 + 16 - 6));
}

#[test]
fn icons_use_the_client_resources_and_crops() {
    assert_eq!(inventory_icon(35), Some((BitmapRef::new(23, 170), None)));
    assert_eq!(inventory_icon(0), None);
    assert_eq!(inventory_icon(-1), None);

    // Paperdoll skips raw graphic 1 (stored graphic 0) but shares the icon id
    // for raw graphic >= 2 (`Gfx_game.cpp:2118-2177`).
    assert_eq!(paperdoll_icon(0), None);
    assert_eq!(paperdoll_icon(1), None);
    assert_eq!(
        paperdoll_icon(2),
        Some((BitmapRef::new(23, 2 * 2 + 100), None))
    );
    assert_eq!(paperdoll_icon(35), Some((BitmapRef::new(23, 170), None)));

    assert_eq!(
        spell_icon(14, false),
        Some((BitmapRef::new(25, 114), Some(IRect::new(0, 0, 34, 32))))
    );
    assert_eq!(
        spell_icon(14, true),
        Some((BitmapRef::new(25, 114), Some(IRect::new(34, 0, 34, 32))))
    );
    // Out-of-range frames clamp to frame 0 (`Gfx_icon.cpp:33-43`).
    assert_eq!(spell_icon_at_frame(14, -2), spell_icon_at_frame(14, 0));
    assert_eq!(spell_icon_at_frame(14, 5), spell_icon_at_frame(14, 0));
    assert_eq!(spell_icon(0, false), None);
    assert_eq!(
        record_icon_source_rect("gfx025"),
        Some(IRect::new(0, 0, 34, 32))
    );
    assert_eq!(record_icon_source_rect("gfx023"), None);
}

#[test]
fn effect_frame_crop_math_including_narrow_sheets() {
    // Worked example effects.md §6.2: W=200, F=4 -> frame width 50.
    for frame in 0..4u32 {
        assert_eq!(
            gfx_ids::effect_frame_rect(200, 100, 4, frame),
            Some(gfx_ids::SourceRect {
                x: 50 * frame,
                y: 0,
                width: 50,
                height: 100,
            })
        );
    }
    // Narrow sheet <= 80: whole sheet for every frame, no clamp of frame.
    for frame in 0..4u32 {
        assert_eq!(
            gfx_ids::effect_frame_rect(80, 90, 4, frame),
            Some(gfx_ids::SourceRect {
                x: 0,
                y: 0,
                width: 80,
                height: 90,
            })
        );
    }
    // Width 81 is split; integer division floors.
    assert_eq!(
        gfx_ids::effect_frame_rect(81, 10, 4, 1),
        Some(gfx_ids::SourceRect {
            x: 20,
            y: 0,
            width: 20,
            height: 10,
        })
    );
    // No clamp to frame_count-1: frame 4 starts at x = 200 (outside sheet).
    assert_eq!(
        gfx_ids::effect_frame_rect(200, 100, 4, 4),
        Some(gfx_ids::SourceRect {
            x: 200,
            y: 0,
            width: 50,
            height: 100,
        })
    );
    assert_eq!(gfx_ids::effect_frame_rect(200, 100, 0, 0), None);
}

#[test]
fn worked_example_n1_all_three_layers_on_tile_4_4() {
    let source = effect_source(&[(101, 200, 100), (102, 200, 100), (103, 200, 100)]);
    // Tile (4,4), scroll 0: view-space origin is (278, 262).
    let tile = (278, 262);

    for frame in 0..4u32 {
        [EffectLayer::Behind, EffectLayer::Blend, EffectLayer::Front]
            .into_iter()
            .for_each(|layer| {
                let sprites = effect_sprites(1, frame, EffectAnchor::Actor(tile), layer, &source);
                assert_eq!(sprites.len(), 1);
                let sprite = sprites[0];
                assert_eq!(sprite.dst, (284, 198));
                assert_eq!(
                    sprite.src_rect,
                    Some(IRect::new(50 * frame as i32, 0, 50, 100))
                );
                match layer {
                    EffectLayer::Behind => {
                        assert_eq!(sprite.src.id, 101);
                        assert_eq!(sprite.blend, Blend::Keyed);
                    }
                    EffectLayer::Blend => {
                        assert_eq!(sprite.src.id, 102);
                        assert_eq!(sprite.blend, Blend::Half);
                    }
                    EffectLayer::Front => {
                        assert_eq!(sprite.src.id, 103);
                        assert_eq!(sprite.blend, Blend::Keyed);
                    }
                }
            });
    }

    // Map effects never draw layer0, even though mapper row 0 enables it.
    assert!(
        effect_sprites(1, 0, EffectAnchor::Tile(tile), EffectLayer::Behind, &source).is_empty()
    );
    assert_eq!(
        effect_sprites(1, 0, EffectAnchor::Tile(tile), EffectLayer::Blend, &source).len(),
        1
    );
    assert_eq!(
        effect_sprites(1, 0, EffectAnchor::Tile(tile), EffectLayer::Front, &source).len(),
        1
    );
}

#[test]
fn worked_example_n10_heal_style_two_layers() {
    // Heal e=9, F=5, L=1: base disabled and not requested/loaded; only 129
    // (blend) and 130 (solid) exist in the source.
    let source = effect_source(&[(129, 250, 100), (130, 250, 100)]);
    let tile = (278, 262);
    for frame in 0..5u32 {
        let behind = effect_sprites(
            10,
            frame,
            EffectAnchor::Actor(tile),
            EffectLayer::Behind,
            &source,
        );
        assert!(behind.is_empty());
        let blend = effect_sprites(
            10,
            frame,
            EffectAnchor::Actor(tile),
            EffectLayer::Blend,
            &source,
        );
        let front = effect_sprites(
            10,
            frame,
            EffectAnchor::Actor(tile),
            EffectLayer::Front,
            &source,
        );
        assert_eq!(blend.len(), 1);
        assert_eq!(front.len(), 1);
        assert_eq!(blend[0].dst, (284, 198));
        assert_eq!(front[0].dst, (284, 198));
        assert_eq!(
            blend[0].src_rect,
            Some(IRect::new(50 * frame as i32, 0, 50, 100))
        );
        assert_eq!(
            front[0].src_rect,
            Some(IRect::new(50 * frame as i32, 0, 50, 100))
        );
        assert_eq!(blend[0].src.id, 129);
        assert_eq!(blend[0].blend, Blend::Half);
        assert_eq!(front[0].src.id, 130);
        assert_eq!(front[0].blend, Blend::Keyed);
    }
    assert_eq!(effect_size(10, &source), Some((50, 100)));
}

#[test]
fn narrow_sheet_uses_whole_sheet_crop_but_divided_centering() {
    // ID 0 (raw graphic 1) all three layers enabled, F=4. Wrapper W/F = 60/4
    // = 15; GetFrameRect returns the whole 60x40 sheet for every frame.
    let mut source = MemoryBitmapSource::new();
    source.insert(BitmapRef::new(24, 101), solid(60, 40, [1, 2, 3, 255]));
    source.insert(BitmapRef::new(24, 102), solid(60, 40, [1, 2, 3, 255]));
    source.insert(BitmapRef::new(24, 103), solid(60, 40, [1, 2, 3, 255]));
    let sprite = effect_sprites(
        1,
        2,
        EffectAnchor::Actor((278, 262)),
        EffectLayer::Behind,
        &source,
    )
    .remove(0);
    assert_eq!(sprite.src_rect, Some(IRect::new(0, 0, 60, 40)));
    // anchor (309, 248) minus (15/2 = 7, 40/2 = 20).
    assert_eq!(sprite.dst, (309 - 7, 248 - 20));
    assert_eq!(effect_size(1, &source), Some((15, 40)));
}

#[test]
fn last_enabled_layer_dimensions_apply_to_all_layers() {
    // Layer 0 is 100x50, layer 2 (last enabled) is 200x80. All layers crop
    // using the shared last-enabled sheet dimensions (Gfx_effect.cpp:93-96).
    let source = effect_source(&[(101, 100, 50), (102, 100, 50), (103, 200, 80)]);
    let behind = effect_sprites(
        1,
        1,
        EffectAnchor::Actor((278, 262)),
        EffectLayer::Behind,
        &source,
    );
    let blend = effect_sprites(
        1,
        1,
        EffectAnchor::Actor((278, 262)),
        EffectLayer::Blend,
        &source,
    );
    let front = effect_sprites(
        1,
        1,
        EffectAnchor::Actor((278, 262)),
        EffectLayer::Front,
        &source,
    );
    for sprite in [behind[0], blend[0], front[0]] {
        assert_eq!(sprite.src_rect, Some(IRect::new(50, 0, 50, 80)));
        assert_eq!(sprite.dst, (309 - 25, 248 - 40));
    }
}

#[test]
fn missing_enabled_layer_aborts_the_effect_load() {
    // Row 0 enables all three; missing layer 103 aborts the whole load.
    let source = effect_source(&[(101, 200, 100), (102, 200, 100)]);
    assert_eq!(effect_size(1, &source), None);
    assert!(
        effect_sprites(
            1,
            0,
            EffectAnchor::Actor((278, 262)),
            EffectLayer::Behind,
            &source
        )
        .is_empty()
    );
}

#[test]
fn layer_presence_table_spot_checks() {
    let all = EffectFlags {
        base: true,
        blend: true,
        solid: true,
    };
    let solid_only = EffectFlags {
        base: false,
        blend: false,
        solid: true,
    };
    let base_only = EffectFlags {
        base: true,
        blend: false,
        solid: false,
    };
    let blend_only = EffectFlags {
        base: false,
        blend: true,
        solid: false,
    };
    let blend_solid = EffectFlags {
        base: false,
        blend: true,
        solid: true,
    };
    let base_blend = EffectFlags {
        base: true,
        blend: true,
        solid: false,
    };
    let base_solid = EffectFlags {
        base: true,
        blend: false,
        solid: true,
    };

    assert_eq!(effect_flags(0), Some(all)); // None
    assert_eq!(effect_flags(1), Some(solid_only)); // Hearts
    assert_eq!(effect_flags(6), Some(base_only)); // Pentagram
    assert_eq!(effect_flags(9), Some(blend_solid)); // Heal
    assert_eq!(effect_flags(12), Some(base_blend)); // UltimaBlast
    assert_eq!(effect_flags(15), Some(base_solid)); // RingFire
    assert_eq!(effect_flags(18), Some(all)); // Whirl
    assert_eq!(effect_flags(19), Some(blend_only)); // Aura
    assert_eq!(effect_flags(29), Some(base_solid)); // PowerWind
    assert_eq!(effect_flags(30), Some(base_solid)); // MagicWhirl
    assert_eq!(effect_flags(33), Some(base_blend)); // GreenFlame
    // Only 0..=33 are initialised in the client; this port has no layers.
    assert_eq!(effect_flags(34), None);
    assert_eq!(effect_flags(239), None);
    assert!(!effect_layer_enabled(34, EffectLayer::Front));

    // Base-only map effects draw nothing at all (MapEffect ignores base and
    // the other layers are disabled): raw graphic 7 = effect id 6.
    let source = effect_source(&[(119, 100, 50)]);
    for layer in EffectLayer::ALL {
        assert!(effect_sprites(7, 0, EffectAnchor::Tile((278, 262)), layer, &source).is_empty());
    }
    // As an actor effect, base-only draws its layer0 behind the actor.
    assert_eq!(
        effect_sprites(
            7,
            0,
            EffectAnchor::Actor((278, 262)),
            EffectLayer::Behind,
            &source
        )
        .len(),
        1
    );
    assert!(
        effect_sprites(
            35,
            0,
            EffectAnchor::Actor((278, 262)),
            EffectLayer::Behind,
            &source
        )
        .is_empty()
    );
    assert!(
        effect_sprites(
            0,
            0,
            EffectAnchor::Actor((278, 262)),
            EffectLayer::Behind,
            &source
        )
        .is_empty()
    );
}

#[test]
fn actor_effect_specific_offsets_match_the_table() {
    // FireBall e=13 (raw graphic 14) with W=60,F=6 -> wrapper (10, 20),
    // synthetic 60x20 sheets.
    let source = effect_source(&[(140, 60, 20), (141, 60, 20)]);
    let tile = (278, 262);
    // frame 2: y offset -(160 - 30*2) = -100; anchor y=248-100=148; minus H/2=10 => 138.
    let sprite = effect_sprites(
        14,
        2,
        EffectAnchor::Actor(tile),
        EffectLayer::Behind,
        &source,
    )
    .remove(0);
    let base = effect_sprites(
        14,
        2,
        EffectAnchor::Tile(tile),
        EffectLayer::Behind,
        &source,
    );
    assert!(base.is_empty());
    assert_eq!(sprite.dst, (309 - 5, 248 - 100 - 10));

    // EnergyBall e=17 (raw graphic 18), solid only resource 154 (70x20), F=7
    // -> wrapper (10,20).
    let source = effect_source(&[(154, 70, 20)]);
    let sprite = effect_sprites(
        18,
        3,
        EffectAnchor::Actor(tile),
        EffectLayer::Front,
        &source,
    )
    .remove(0);
    assert_eq!(sprite.dst, (309 - 5, 248 - 30 - 10));

    // Aura e=19 (raw graphic 20), blend only 530x112, F=5 -> wrapper (106,112).
    let source = effect_source(&[(159, 530, 112)]);
    let sprite = effect_sprites(
        20,
        1,
        EffectAnchor::Actor(tile),
        EffectLayer::Blend,
        &source,
    )
    .remove(0);
    assert_eq!(sprite.dst, (309 - 53, 248 - 12 - 56));

    // Whirl e=18 (raw graphic 19), 240x85, F=4 -> wrapper (60,85).
    let source = effect_source(&[(155, 240, 85), (156, 240, 85), (157, 240, 85)]);
    let expectations = [
        (0, 309 - 20 - 30, 248 - 10 - 42),
        (1, 309 - 30, 248 + 14 - 10 - 42),
        (2, 309 + 20 - 30, 248 - 10 - 42),
        (3, 309 - 30, 248 - 14 - 10 - 42),
    ];
    for (frame, expected_x, expected_y) in expectations {
        let sprite = effect_sprites(
            19,
            frame,
            EffectAnchor::Actor(tile),
            EffectLayer::Behind,
            &source,
        )
        .remove(0);
        assert_eq!(sprite.dst, (expected_x, expected_y));
    }
}

#[test]
fn walking_effect_offsets_follow_the_direction_table() {
    use EffectWalkDirection::{Down, Left, Right, Up};
    assert_eq!(walking_effect_offset(Left, 0), (24, 12));
    assert_eq!(walking_effect_offset(Up, 0), (-24, 12));
    assert_eq!(walking_effect_offset(Right, 0), (-24, -12));
    assert_eq!(walking_effect_offset(Down, 0), (24, -12));
    assert_eq!(walking_effect_offset(Left, 2), (8, 4));
    assert_eq!(walking_effect_offset(Up, 2), (-8, 4));
    assert_eq!(walking_effect_offset(Right, 2), (-8, -4));
    assert_eq!(walking_effect_offset(Down, 2), (8, -4));
}

#[test]
fn preview_scene_orders_layers_and_centres_the_effect() {
    let source = effect_source(&[(101, 200, 100), (102, 200, 100), (103, 200, 100)]);
    let scene = effect_preview_scene(1, 1, 320, 240, &source);
    assert_eq!(scene.sprites.len(), 3);
    let ids: Vec<u32> = scene.sprites.iter().map(|s| s.src.id).collect();
    assert_eq!(ids, vec![101, 102, 103]);
    assert_eq!(scene.sprites[0].blend, Blend::Keyed);
    assert_eq!(scene.sprites[1].blend, Blend::Half);
    assert_eq!(scene.sprites[2].blend, Blend::Keyed);
    // Effect anchor is view centre (160,120); wrapper is (50,100).
    for sprite in &scene.sprites {
        assert_eq!(sprite.dst, (160 - 25, 120 - 50));
        assert_eq!(sprite.src_rect, Some(IRect::new(50, 0, 50, 100)));
    }
}

#[test]
fn effect_timing_uses_the_magic_mapper_and_clock() {
    assert_eq!(
        effect_timing(0),
        Some(crate::EffectTiming {
            frames: 4,
            loops: 2
        })
    );
    assert_eq!(
        effect_timing(9),
        Some(crate::EffectTiming {
            frames: 5,
            loops: 1
        })
    );
    assert_eq!(
        effect_timing(30),
        Some(crate::EffectTiming {
            frames: 15,
            loops: 1
        })
    );
    assert_eq!(
        effect_timing(33),
        Some(crate::EffectTiming {
            frames: 5,
            loops: 1
        })
    );
    assert_eq!(effect_timing(34), None);

    // Actor effect N=1 (F=4,L=2) started at tick 0: passes 1..7 render
    // frames 1,2,3,0,1,2,3; pass 0 and pass 8 render nothing.
    let started_at = 0;
    assert_eq!(
        Clock::from_ticks(0).actor_spell_effect_frame(started_at, 0),
        None
    );
    let frames: Vec<Option<u8>> = (1..=8)
        .map(|pass| {
            Clock::from_ticks(pass * crate::clock::ANIMATE_TICKS)
                .actor_spell_effect_frame(started_at, 0)
        })
        .collect();
    assert_eq!(
        frames,
        vec![
            Some(1),
            Some(2),
            Some(3),
            Some(0),
            Some(1),
            Some(2),
            Some(3),
            None
        ]
    );

    // Map effect N=1 can draw frame 0 before the first animate and finishes on
    // pass L*F = 8.
    assert_eq!(Clock::from_ticks(0).map_spell_effect_frame(0, 0), Some(0));
    assert_eq!(
        Clock::from_ticks(7 * crate::clock::ANIMATE_TICKS).map_spell_effect_frame(0, 0),
        Some(3)
    );
    assert_eq!(
        Clock::from_ticks(8 * crate::clock::ANIMATE_TICKS).map_spell_effect_frame(0, 0),
        None
    );
}

#[test]
fn emote_table_bubble_rectangles_and_alpha_schedule() {
    let table = [
        (1, 1),
        (3, 5),
        (6, 9),
        (5, 13),
        (8, 17),
        (4, 21),
        (7, 25),
        (2, 29),
        (10, 33),
        (9, 37),
        (11, 41),
        (12, 45),
        (13, 49),
        (14, 53),
        (15, 57),
    ];
    for (emote, first) in table {
        assert_eq!(emote_first_frame(emote), Some(first));
    }
    assert_eq!(emote_first_frame(0), None);
    assert_eq!(emote_first_frame(16), None);

    assert_eq!(emote_face_index(14), Some(10));
    assert_eq!(emote_face_index(1), Some(0));
    assert_eq!(emote_face_index(13), Some(12));
    assert_eq!(emote_face_rect(14), Some(IRect::new(130, 0, 13, 14)));

    // Emote 3 starts at sheet frame 5, so frame 0 uses index 4 (x = 200).
    let sprites = emote_sprites(3, 0, (278, 134));
    assert_eq!(sprites.len(), 1);
    assert_eq!(sprites[0].src, BitmapRef::new(2, 138));
    assert_eq!(sprites[0].src_rect, Some(IRect::new(200, 0, 50, 50)));
    assert_eq!(sprites[0].blend, Blend::Alpha(170));
    assert_eq!(sprites[0].dst, (278 + 6, 134 - 92));

    let sprites = emote_sprites(3, 1, (278, 134));
    assert_eq!(sprites[0].src_rect, Some(IRect::new(250, 0, 50, 50)));
    assert_eq!(sprites[0].blend, Blend::Alpha(150));

    let sprites = emote_sprites(3, 2, (278, 134));
    assert_eq!(sprites[0].src_rect, Some(IRect::new(300, 0, 50, 50)));
    assert_eq!(sprites[0].blend, Blend::Alpha(130));

    // Frame 3 and later are not visible in the client's schedule.
    assert!(emote_sprites(3, 3, (278, 134)).is_empty());
    assert!(emote_sprites(0, 0, (278, 134)).is_empty());
}

// --- Real-data contact sheets -------------------------------------------------

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let counter = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "eostudio-render-r4-{label}-{}-{counter}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create temp test directory");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn read_tree(root: &Path) -> Vec<VanillaFile> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<VanillaFile>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .expect("read test data directory")
            .map(|entry| entry.expect("entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .expect("path under root")
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push(VanillaFile {
                    path: relative,
                    bytes: std::fs::read(&path).expect("read test data file"),
                });
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort_by(|left, right| left.path.cmp(&right.path));
    out
}

struct Fixture {
    source: ProjectBitmapSource,
    _temp: TempDir,
}

fn build_fixture(label: &str, gfx_names: &[&str]) -> Option<Fixture> {
    let root = eostudio_testdata::path()?;
    let server = root.join("server");
    let client_dir = root.join("client");
    if !server.is_dir() {
        eprintln!("skipping {label}: test data server directory is missing");
        return None;
    }
    let mut project =
        Project::from_preset("0.3.x", "R4 contact sheet", "0.3.x").expect("create preset project");
    let vanilla_files = read_tree(&server);
    vanilla::import(&vanilla_files, &mut project).expect("import vanilla server test data");

    let mut client_files = Vec::new();
    for name in gfx_names {
        let relative = format!("gfx/{name}.egf");
        let path = client_dir.join(&relative);
        if !path.is_file() {
            eprintln!("skipping {label}: missing {}", path.display());
            return None;
        }
        client_files.push(ClientFile {
            path: relative,
            bytes: std::fs::read(&path).expect("read test client gfx"),
        });
    }
    client::import(&client_files, &mut project).expect("import client gfx test data");

    let temp = TempDir::new(label);
    let temp_root = temp.path.to_string_lossy().into_owned();
    let native = NativeFs;
    project
        .save(&native, &temp_root)
        .expect("save temp test project");
    let loaded = Project::load(&native, &temp_root).expect("load temp test project");
    let fs: Arc<dyn Fs> = Arc::new(native);
    let source = ProjectBitmapSource::new(loaded, fs, temp_root);
    Some(Fixture {
        source,
        _temp: temp,
    })
}

fn write_contact_sheet(path: &str, image: &Rgba8) {
    let image = Rgba8Image {
        width: image.width,
        height: image.height,
        pixels: image.pixels.clone(),
    };
    let png = encode_png(&image).expect("encode contact sheet PNG");
    let path = Path::new(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create contact sheet directory");
    }
    std::fs::write(path, png).expect("write contact sheet");
    eprintln!(
        "wrote contact sheet {} ({}x{})",
        path.display(),
        image.width,
        image.height
    );
}

fn sample_ground_tile(source: &ProjectBitmapSource) -> Option<BitmapRef> {
    // Pick a real ground tile: the most common non-zero graphic in the ground
    // layer of all project maps. The stored map graphic `g` is gfx003 resource
    // `g + 100` (`docs/rendering/map.md` §3.1). Never use the pillow
    // (resource 100), which the client only draws under items in locker, chest
    // and trade views.
    let project = source.project();
    let mut counts: BTreeMap<i32, usize> = BTreeMap::new();
    let first_layer = project
        .map_schema()
        .and_then(|schema| schema.map.as_ref())
        .and_then(|map| map.graphic_layers.first())
        .map(|layer| layer.key.clone());
    for map in project.map_documents.values() {
        let Some(layer) = first_layer
            .as_ref()
            .and_then(|key| map.graphic_layers.get(key))
        else {
            continue;
        };
        for row in &layer.rows {
            for tile in &row.tiles {
                if tile.graphic > 0 {
                    *counts.entry(tile.graphic).or_insert(0) += 1;
                }
            }
        }
    }
    let mut candidates: Vec<(i32, usize)> = counts.into_iter().collect();
    candidates.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    for (graphic, _) in candidates {
        let Some(id) = u32::try_from(graphic)
            .ok()
            .and_then(|graphic| graphic.checked_add(100))
        else {
            continue;
        };
        if id == 100 {
            continue;
        }
        let reference = BitmapRef::new(3, id);
        if source.size(reference) != Some((64, 32)) {
            continue;
        }
        let Some(image) = source.pixels(reference) else {
            continue;
        };
        if image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
        {
            return Some(reference);
        }
    }
    None
}

fn item_graphic_field(project: &Project, key_name: &str) -> Option<i64> {
    let records = project.tables.get("items")?;
    for (key, record) in records {
        if key.as_str() == key_name
            && let Some(Value::Int(graphic)) = record.get("graphic_id")
        {
            return Some(*graphic);
        }
    }
    None
}

fn gold_graphic(project: &Project) -> Option<i64> {
    if let Some(graphic) = item_graphic_field(project, "gold") {
        return Some(graphic);
    }
    let lock = project.lock.table("items")?;
    let key = lock.key_of(gfx_ids::GOLD_ITEM_ID as u32)?;
    let record = project.tables.get("items")?.get(key)?;
    match record.get("graphic_id") {
        Some(Value::Int(graphic)) => Some(*graphic),
        _ => None,
    }
}

fn assorted_items(source: &ProjectBitmapSource, count: usize) -> Vec<(String, i64)> {
    let project = source.project();
    let Some(records) = project.tables.get("items") else {
        return Vec::new();
    };
    let mut keys: Vec<&str> = records.keys().map(|key| key.as_str()).collect();
    keys.sort_unstable();
    let mut chosen: Vec<(String, i64)> = Vec::new();
    for key in keys {
        if key == "gold" {
            continue;
        }
        let Some(record) = records.get(key) else {
            continue;
        };
        let Some(Value::Int(graphic)) = record.get("graphic_id") else {
            continue;
        };
        if *graphic <= 0 || chosen.iter().any(|(_, g)| g == graphic) {
            continue;
        }
        let Some(resource) = gfx_ids::item_ground_graphic(*graphic) else {
            continue;
        };
        if source.size(BitmapRef::new(23, resource)).is_some() {
            chosen.push((key.to_owned(), *graphic));
            if chosen.len() == count {
                break;
            }
        }
    }
    chosen
}

#[test]
fn real_data_items_contact_sheet() {
    let Some(fixture) = build_fixture("items", &["gfx003", "gfx023", "gfx025"]) else {
        return;
    };
    let source = &fixture.source;
    let project = source.project();
    let Some(tile_ref) = sample_ground_tile(source) else {
        eprintln!("skipping items_contact_sheet: no 64x32 ground tile in gfx003");
        return;
    };
    let Some(gold_g) = gold_graphic(project) else {
        eprintln!("skipping items_contact_sheet: gold item graphic is missing");
        return;
    };
    let assorted = assorted_items(source, 12);
    if assorted.len() < 12 {
        eprintln!("skipping items_contact_sheet: fewer than 12 drawable ground items");
        return;
    }

    let mut scene = Scene {
        sprites: Vec::new(),
        lines: Vec::new(),
        clear: Some([24, 26, 34]),
    };

    // Ground items: 6 gold piles + 12 assorted items on sampled tile diamonds.
    let ground_cols = 6usize;
    let ground_cell_w = 120i32;
    let ground_cell_h = 96i32;
    let gold_amounts = [1i64, 10, 100, 1000, 10000, 100000];
    let mut ground_items: Vec<GroundItem> = gold_amounts
        .iter()
        .map(|&amount| GroundItem {
            item_graphic: gold_g,
            amount,
            is_gold: true,
        })
        .collect();
    ground_items.extend(assorted.iter().map(|(_, graphic)| GroundItem {
        item_graphic: *graphic,
        amount: 1,
        is_gold: false,
    }));
    for (index, item) in ground_items.iter().enumerate() {
        let col = (index % ground_cols) as i32;
        let row = (index / ground_cols) as i32;
        let cell_x = col * ground_cell_w;
        let cell_y = row * ground_cell_h;
        let tile_anchor = (cell_x + 28, cell_y + 48);
        scene.push(Sprite::new(tile_ref, tile_anchor));
        scene
            .sprites
            .extend(ground_item_sprites_for_tile(source, &[*item], tile_anchor));
    }
    let ground_rows = ground_items.len().div_ceil(ground_cols) as i32;
    let mut cursor_y = ground_rows * ground_cell_h + 12;

    // Inventory icons for the 12 assorted items.
    let icon_cell_w = 120i32;
    let icon_cell_h = 112i32;
    for (index, (_, graphic)) in assorted.iter().enumerate() {
        let Some((reference, src_rect)) = inventory_icon(*graphic) else {
            continue;
        };
        let Some((width, height)) = source.size(reference) else {
            continue;
        };
        let col = (index % 6) as i32;
        let row = (index / 6) as i32;
        let cell_x = col * icon_cell_w;
        let cell_y = cursor_y + row * icon_cell_h;
        let dst = (
            cell_x + (icon_cell_w - width as i32) / 2,
            cell_y + (icon_cell_h - height as i32) / 2,
        );
        scene.sprites.push(Sprite {
            src: reference,
            src_rect,
            dst,
            flip_x: false,
            blend: Blend::Keyed,
        });
    }
    cursor_y += 2 * icon_cell_h + 12;

    // Spell icon frames (normal and highlighted) in gfx025.
    let icon_graphics = [1i64, 2, 3, 4, 5, 6];
    for (index, icon_graphic) in icon_graphics.iter().enumerate() {
        let cell_x = index as i32 * 120;
        let cell_y = cursor_y + 8;
        for (frame_index, highlighted) in [(0, false), (1, true)] {
            let Some((reference, src_rect)) = spell_icon(*icon_graphic, highlighted) else {
                continue;
            };
            scene.sprites.push(Sprite {
                src: reference,
                src_rect,
                dst: (cell_x + 20 + frame_index * 44, cell_y),
                flip_x: false,
                blend: Blend::Keyed,
            });
        }
    }
    let sheet_width = 6 * ground_cell_w as u32;
    let sheet_height = (cursor_y + 40 + 8) as u32;
    let (image, stats) = rasterise_with_stats(
        &scene,
        source,
        sheet_width,
        sheet_height,
        Camera::identity(),
    );
    assert_eq!(stats.sprites_skipped, 0, "all item-sheet bitmaps must load");
    assert!(stats.sprites_drawn > 0);
    write_contact_sheet(
        "/tmp/claude-1000/s/063824200243/scratchpad/items.png",
        &image,
    );
    assert_local_golden("items_contact_sheet", &image);
}

#[test]
fn real_data_effects_contact_sheet() {
    let Some(fixture) = build_fixture("effects", &["gfx003", "gfx024"]) else {
        return;
    };
    let source = &fixture.source;
    let Some(tile_ref) = sample_ground_tile(source) else {
        eprintln!("skipping effects_contact_sheet: no 64x32 ground tile in gfx003");
        return;
    };

    // Four heal-type spell graphics (10, 20, 22, 33) and four damage/attack
    // type graphics (14, 17, 19, 34) covering all layer combinations.
    let graphics: [i64; 8] = [10, 20, 22, 33, 14, 17, 19, 34];
    let mut max_frames = 0u32;
    let mut max_width = 0u32;
    let mut max_height = 0u32;
    for &graphic in &graphics {
        let effect_id = (graphic - 1) as u8;
        let timing = effect_timing(effect_id).expect("known effect timing");
        max_frames = max_frames.max(u32::from(timing.frames));
        if let Some((width, height)) = effect_size(graphic, source) {
            max_width = max_width.max(width);
            max_height = max_height.max(height);
        }
    }
    if max_frames == 0 || max_width == 0 || max_height == 0 {
        eprintln!("skipping effects_contact_sheet: selected effects are missing from gfx024");
        return;
    }

    let cell_w = (max_width + 32).max(100) as i32;
    let cell_h = (max_height + 24).max(80) as i32;
    let mut scene = Scene {
        sprites: Vec::new(),
        lines: Vec::new(),
        clear: Some([20, 22, 30]),
    };
    for (row, &graphic) in graphics.iter().enumerate() {
        let effect_id = (graphic - 1) as u8;
        let timing = effect_timing(effect_id).expect("known effect timing");
        for frame in 0..u32::from(timing.frames) {
            let cell_x = frame as i32 * cell_w;
            let cell_y = row as i32 * cell_h;
            // Place the effect anchor at the cell centre:
            // effect anchor = tile origin + (31, -14).
            let tile_anchor = (cell_x + cell_w / 2 - 31, cell_y + cell_h / 2 + 14);
            scene.push(Sprite::new(tile_ref, tile_anchor));
            for layer in EffectLayer::ALL {
                scene.sprites.extend(effect_sprites(
                    graphic,
                    frame,
                    EffectAnchor::Actor(tile_anchor),
                    layer,
                    source,
                ));
            }
        }
    }
    let width = max_frames as i32 * cell_w;
    let height = graphics.len() as i32 * cell_h;
    let (image, stats) = rasterise_with_stats(
        &scene,
        source,
        width as u32,
        height as u32,
        Camera::identity(),
    );
    assert_eq!(
        stats.sprites_skipped, 0,
        "all contact-sheet bitmaps must load"
    );
    write_contact_sheet(
        "/tmp/claude-1000/s/063824200243/scratchpad/effects.png",
        &image,
    );
    assert_local_golden("effects_contact_sheet", &image);
}
