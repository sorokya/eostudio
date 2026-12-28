//! Unit and real-data contact-sheet tests for the actor builders (M4 R3).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use eostudio_core::project::{Fs, NativeFs, Project};
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{Role, Schema, presets};
use eostudio_formats::client::{self, ClientFile};
use eostudio_formats::vanilla::{self, VanillaFile};

use crate::testing::{MemoryBitmapSource, ProjectBitmapSource, assert_local_golden};
use crate::types::{
    BitmapRef, BitmapSource, Blend, CLIENT_CLEAR, Camera, IRect, Rgba8, Sprite, source_pixel_key,
};
use crate::{Clock, Scene, rasterise};

use super::character::{
    Destination, EquipSlot, SheetLayer, SheetSide, character_sheet_layers, resolve_destination,
};
use super::*;

fn expected_layer(
    slot: u8,
    gfx: u16,
    resource: u32,
    crop: Option<IRect>,
    offset: (i32, i32),
    pixel_keyed: bool,
) -> SheetLayer {
    SheetLayer {
        slot,
        gfx,
        resource,
        crop,
        offset,
        pixel_keyed,
    }
}

#[test]
fn direction_numbering_and_sheet_rules() {
    assert_eq!(Direction::Down.as_u8(), 0);
    assert_eq!(Direction::Left.as_u8(), 1);
    assert_eq!(Direction::Up.as_u8(), 2);
    assert_eq!(Direction::Right.as_u8(), 3);
    assert_eq!(Direction::from_u8(2), Some(Direction::Up));
    assert_eq!(Direction::from_u8(4), None);
    // `direction > FacingDirection_Left` mirrors Up and Right
    // (`docs/rendering/actors.md` §0.3).
    assert!(!Direction::Down.is_mirrored());
    assert!(!Direction::Left.is_mirrored());
    assert!(Direction::Up.is_mirrored());
    assert!(Direction::Right.is_mirrored());
    // Front sheet is Down-facing pixels (Down/Right); back is Left (Left/Up).
    assert!(Direction::Down.uses_front_sheet());
    assert!(!Direction::Left.uses_front_sheet());
    assert!(!Direction::Up.uses_front_sheet());
    assert!(Direction::Right.uses_front_sheet());
    assert_eq!(Gender::Female.as_i32(), 0);
    assert_eq!(Gender::Male.as_i32(), 1);
}

#[test]
fn npc_offset_and_size_tables_spot_check() {
    // `docs/rendering/actors.md` §1.6; `K/Sys_npcs.cpp:17-319`.
    let g1 = npc_graphic_info(1).expect("graphic 1");
    assert_eq!(g1.frame_offset, (0, 16));
    assert_eq!(g1.attack_offset, (0, 0));
    assert_eq!(g1.head_height, 4);
    assert!(!g1.idle_animation);

    let g2 = npc_graphic_info(2).expect("graphic 2");
    assert_eq!(g2.frame_offset, (0, 18));
    assert_eq!(g2.attack_offset, (-6, -3));

    // Index 10 is assigned twice; the second assignment (-15, 9) wins.
    let g11 = npc_graphic_info(11).expect("graphic 11");
    assert_eq!(g11.frame_offset, (-15, 9));
    assert_eq!(g11.attack_offset, (-4, -2));
    assert_eq!(g11.head_height, 40);

    let g22 = npc_graphic_info(22).expect("graphic 22");
    assert_eq!(g22.frame_offset, (0, 11));
    assert!(g22.idle_animation);

    let g50 = npc_graphic_info(50).expect("graphic 50");
    assert_eq!(g50.frame_offset, (4, 10));
    assert_eq!(g50.attack_offset, (-6, -3));
    assert_eq!(g50.head_height, 82);
    assert!(g50.idle_animation);

    let g135 = npc_graphic_info(135).expect("graphic 135");
    assert_eq!(g135.frame_offset, (0, 18));
    assert_eq!(g135.attack_offset, (0, 5));
    assert_eq!(g135.head_height, 41);

    // Graphics 171..=240 have the zero defaults (only indices 0..=169 are
    // assigned).
    let g171 = npc_graphic_info(171).expect("graphic 171");
    assert_eq!(g171.frame_offset, (0, 0));
    assert_eq!(g171.attack_offset, (0, 0));
    assert_eq!(g171.head_height, 0);
    assert!(!g171.idle_animation);
    let g240 = npc_graphic_info(240).expect("graphic 240");
    assert_eq!(g240.frame_offset, (0, 0));
    assert_eq!(npc_graphic_info(0), None);
    assert_eq!(npc_graphic_info(241), None);
}

#[test]
fn npc_sprite_ids_frames_and_offsets_are_hand_worked() {
    // Graphic 1: R = 40*1+61 = 101, frame offset (0,16).
    // Tile anchor (100,200) -> NPC anchor (131,240).
    // Frame size 20x40 -> left 121, top 200; base offset y lifts to 184.
    let base = npc_sprites_with_size(
        1,
        Direction::Down,
        NpcAction::Stand,
        0,
        (100, 200),
        None,
        (20, 40),
    );
    assert_eq!(base.len(), 1);
    assert_eq!(
        base[0],
        Sprite {
            src: BitmapRef::new(21, 101),
            src_rect: None,
            dst: (121, 184),
            flip_x: false,
            blend: Blend::Keyed,
        }
    );

    // Every direction/stand frame slot and side.
    for (direction, resource, flip) in [
        (Direction::Down, 101, false),
        (Direction::Left, 103, false),
        (Direction::Up, 103, true),
        (Direction::Right, 101, true),
    ] {
        let sprites = npc_sprites_with_size(
            1,
            direction,
            NpcAction::Stand,
            0,
            (100, 200),
            None,
            (20, 40),
        );
        assert_eq!(sprites.len(), 1, "{direction:?}");
        assert_eq!(
            sprites[0].src,
            BitmapRef::new(21, resource),
            "{direction:?}"
        );
        assert_eq!(sprites[0].dst, (121, 184), "{direction:?}");
        assert_eq!(sprites[0].flip_x, flip, "{direction:?}");
        assert_eq!(sprites[0].src_rect, None);
    }

    // Idle graphic 22: R = 40*22+61 = 941; frame 1 is only loaded for
    // graphics with has_idle_animation.
    for (direction, resource) in [
        (Direction::Down, 942),
        (Direction::Left, 944),
        (Direction::Up, 944),
        (Direction::Right, 942),
    ] {
        let sprites =
            npc_sprites_with_size(22, direction, NpcAction::Stand, 1, (0, 0), None, (20, 40));
        assert_eq!(
            sprites[0].src,
            BitmapRef::new(21, resource),
            "{direction:?}"
        );
    }
    // Graphic 1 has no idle animation, so frame 1 stays on frame 0.
    let no_idle = npc_sprites_with_size(
        1,
        Direction::Down,
        NpcAction::Stand,
        1,
        (100, 200),
        None,
        (20, 40),
    );
    assert_eq!(no_idle[0].src, BitmapRef::new(21, 101));

    // Walk steps 0..=3: sheet frames 2..=5, front R+4..R+7, back R+8..R+11.
    let walk_down = [
        ((145, 172), 105u32),
        ((137, 176), 106),
        ((129, 180), 107),
        ((121, 184), 108),
    ];
    for (frame, (dst, resource)) in walk_down.into_iter().enumerate() {
        let sprites = npc_sprites_with_size(
            1,
            Direction::Down,
            NpcAction::Walk,
            frame as u8,
            (100, 200),
            None,
            (20, 40),
        );
        assert_eq!(
            sprites[0].src,
            BitmapRef::new(21, resource),
            "frame {frame}"
        );
        assert_eq!(sprites[0].dst, dst, "frame {frame}");
        assert!(!sprites[0].flip_x);
    }
    let walk_up = [
        ((97, 196), 109u32),
        ((105, 192), 110),
        ((113, 188), 111),
        ((121, 184), 112),
    ];
    for (frame, (dst, resource)) in walk_up.into_iter().enumerate() {
        let sprites = npc_sprites_with_size(
            1,
            Direction::Up,
            NpcAction::Walk,
            frame as u8,
            (100, 200),
            None,
            (20, 40),
        );
        assert_eq!(
            sprites[0].src,
            BitmapRef::new(21, resource),
            "frame {frame}"
        );
        assert_eq!(sprites[0].dst, dst, "frame {frame}");
        assert!(sprites[0].flip_x);
    }

    // Graphic 2: R = 141, frame offset (0,18), attack offset (-6,-3).
    // Anchor (100,200) -> base left 121, base top 240-40-18 = 182.
    let attack0 = npc_sprites_with_size(
        2,
        Direction::Down,
        NpcAction::Attack,
        0,
        (100, 200),
        None,
        (20, 40),
    );
    assert_eq!(attack0[0].src, BitmapRef::new(21, 153));
    assert_eq!(attack0[0].dst, (121, 182));
    assert!(!attack0[0].flip_x);

    for (direction, resource, dst, flip) in [
        (Direction::Down, 154u32, (115, 185), false),
        (Direction::Left, 156, (115, 179), false),
        (Direction::Up, 156, (127, 179), true),
        (Direction::Right, 154, (127, 185), true),
    ] {
        // Attack steps 1..=3 all draw sheet frame 7 with the attack offset.
        for frame in 1..=3u8 {
            let sprites = npc_sprites_with_size(
                2,
                direction,
                NpcAction::Attack,
                frame,
                (100, 200),
                None,
                (20, 40),
            );
            assert_eq!(
                sprites[0].src,
                BitmapRef::new(21, resource),
                "{direction:?} {frame}"
            );
            assert_eq!(sprites[0].dst, dst, "{direction:?} {frame}");
            assert_eq!(sprites[0].flip_x, flip);
        }
    }

    // Alt attack sheet frame 8: front R+16, back R+17; step 3 falls through
    // to standing frame 0.
    for (direction, resource, flip) in [
        (Direction::Down, 157u32, false),
        (Direction::Left, 158, false),
        (Direction::Up, 158, true),
        (Direction::Right, 157, true),
    ] {
        for frame in 0..=2u8 {
            let sprites = npc_sprites_with_size(
                2,
                direction,
                NpcAction::AltAttack,
                frame,
                (100, 200),
                None,
                (20, 40),
            );
            assert_eq!(sprites[0].src, BitmapRef::new(21, resource));
            assert_eq!(sprites[0].dst, (121, 182));
            assert_eq!(sprites[0].flip_x, flip);
        }
        let fallback = npc_sprites_with_size(
            2,
            direction,
            NpcAction::AltAttack,
            3,
            (100, 200),
            None,
            (20, 40),
        );
        let stand_resource = if direction.uses_front_sheet() {
            141
        } else {
            143
        };
        assert_eq!(fallback[0].src, BitmapRef::new(21, stand_resource));
        assert_eq!(fallback[0].dst, (121, 182));
    }

    // Alpha: stand/walk use the passed alpha; attack/alt-attack branches are
    // always opaque (`docs/rendering/actors.md` §1.5).
    let translucent = npc_sprites_with_size(
        1,
        Direction::Down,
        NpcAction::Stand,
        0,
        (100, 200),
        Some(128),
        (20, 40),
    );
    assert_eq!(translucent[0].blend, Blend::Alpha(128));
    let opaque = npc_sprites_with_size(
        2,
        Direction::Down,
        NpcAction::Attack,
        0,
        (100, 200),
        Some(128),
        (20, 40),
    );
    assert_eq!(opaque[0].blend, Blend::Keyed);
    let alt_opaque = npc_sprites_with_size(
        2,
        Direction::Down,
        NpcAction::AltAttack,
        0,
        (100, 200),
        Some(128),
        (20, 40),
    );
    assert_eq!(alt_opaque[0].blend, Blend::Keyed);
    let alt_fallback = npc_sprites_with_size(
        2,
        Direction::Down,
        NpcAction::AltAttack,
        3,
        (100, 200),
        Some(128),
        (20, 40),
    );
    assert_eq!(alt_fallback[0].blend, Blend::Alpha(128));

    // Out-of-range graphics and missing frame sizes draw nothing.
    assert!(
        npc_sprites_with_size(
            0,
            Direction::Down,
            NpcAction::Stand,
            0,
            (0, 0),
            None,
            (20, 40)
        )
        .is_empty()
    );
    assert!(
        npc_sprites_with_size(
            241,
            Direction::Down,
            NpcAction::Stand,
            0,
            (0, 0),
            None,
            (20, 40)
        )
        .is_empty()
    );
}

#[test]
fn npc_sprites_uses_first_frame_size_from_source() {
    let mut source = MemoryBitmapSource::new();
    source.insert(
        BitmapRef::new(21, 101),
        Rgba8::filled(20, 40, [10, 10, 10, 255]),
    );
    let sprites = npc_sprites(
        1,
        Direction::Down,
        NpcAction::Stand,
        0,
        (100, 200),
        None,
        &source,
    );
    assert_eq!(sprites[0].dst, (121, 184));
    assert_eq!(
        sprites,
        npc_sprites_with_size(
            1,
            Direction::Down,
            NpcAction::Stand,
            0,
            (100, 200),
            None,
            (20, 40)
        )
    );
    let missing = npc_sprites(
        2,
        Direction::Down,
        NpcAction::Stand,
        0,
        (0, 0),
        None,
        &source,
    );
    assert!(missing.is_empty());
}

#[test]
fn character_worked_example_sheet_layers_match_act6() {
    // `docs/rendering/actors.md` §6 worked example: female, direction Right,
    // walk frame 2 (slot 3).
    let appearance = Appearance {
        gender: Gender::Female,
        skin: 0,
        hair_style: 1,
        hair_color: 2,
    };
    let equipment = Equipment {
        boots: Some(DollGraphic::new(2)),
        armor: Some(DollGraphic::new(3)),
        hat: Some(DollGraphic::new(4)),
        weapon: Some(DollGraphic::new(5)),
        shield: Some(DollGraphic::new(2)),
    };
    let (side, slot, layers) = character_sheet_layers(
        &appearance,
        &equipment,
        Direction::Right,
        CharacterAction::Walk,
        2,
    );
    assert_eq!(side, SheetSide::Front);
    assert_eq!(slot, 3);
    assert_eq!(
        layers,
        vec![
            expected_layer(3, 18, 505, None, (0, 0), false),
            expected_layer(3, 10, 109, None, (28, 8), false),
            expected_layer(3, 8, 102, Some(IRect::new(52, 0, 26, 61)), (30, 19), false),
            expected_layer(3, 12, 145, None, (26, 56), false),
            expected_layer(3, 14, 205, None, (26, 7), false),
            expected_layer(3, 10, 110, None, (28, 8), false),
            expected_layer(3, 16, 131, None, (28, 5), true),
            expected_layer(3, 20, 155, None, (19, 34), false),
        ]
    );

    // Matching back-sheet build for the same slot from §6.
    let (back_side, back_slot, back_layers) = character_sheet_layers(
        &appearance,
        &equipment,
        Direction::Left,
        CharacterAction::Walk,
        2,
    );
    assert_eq!(back_side, SheetSide::Back);
    assert_eq!(back_slot, 3);
    assert_eq!(
        back_layers,
        vec![
            expected_layer(3, 18, 509, None, (0, 0), false),
            expected_layer(3, 10, 111, None, (28, 8), false),
            expected_layer(3, 8, 102, Some(IRect::new(156, 0, 26, 61)), (30, 19), false),
            expected_layer(3, 12, 149, None, (26, 56), false),
            expected_layer(3, 14, 209, None, (26, 7), false),
            expected_layer(3, 10, 112, None, (28, 8), false),
            expected_layer(3, 16, 133, None, (28, 5), true),
            expected_layer(3, 20, 159, None, (19, 34), false),
        ]
    );
}

#[test]
fn character_worked_example_final_draw_calls() {
    // `docs/rendering/actors.md` §6 final map draw call: Right is the
    // front_sheet slot 3, composed into one 68x84 cell and blitted mirrored
    // with black as the transparent key. With tile anchor (0,0), the player
    // anchor relative to the ground tile is (23,-40), so the frame left/top
    // is (-1,-63).
    let appearance = Appearance {
        gender: Gender::Female,
        skin: 0,
        hair_style: 1,
        hair_color: 2,
    };
    let equipment = Equipment {
        boots: Some(DollGraphic::new(2)),
        armor: Some(DollGraphic::new(3)),
        hat: Some(DollGraphic::new(4)),
        weapon: Some(DollGraphic::new(5)),
        shield: Some(DollGraphic::new(2)),
    };
    let source = MemoryBitmapSource::new();
    let sprites = character_sprites(
        appearance,
        equipment,
        Direction::Right,
        CharacterAction::Walk,
        2,
        (0, 0),
        &source,
    );
    assert_eq!(
        sprites.len(),
        1,
        "one composed cell sprite, not per-layer sprites"
    );
    let sprite = sprites[0];
    assert_eq!(sprite.src.gfx, crate::types::CHARACTER_CELL_GFX);
    assert_eq!(sprite.src_rect, None);
    assert_eq!(sprite.dst, (-1, -63));
    assert!(sprite.flip_x);
    assert_eq!(sprite.blend, Blend::Keyed);
    assert_eq!(source.size(sprite.src), Some((68, 84)));

    // The same finished cell can be blitted with the client's translucent
    // alpha or half blend; the cell is one sprite in both cases.
    for blend in [Blend::Alpha(100), Blend::Half] {
        let blended = character_sprites_with_blend(
            appearance,
            equipment,
            Direction::Right,
            CharacterAction::Walk,
            2,
            (0, 0),
            &source,
            blend,
        );
        assert_eq!(blended.len(), 1);
        assert_eq!(blended[0].blend, blend);
        assert_eq!(blended[0].src, sprite.src);
        assert!(blended[0].flip_x);
    }
}

#[test]
fn character_destination_rects_follow_actors_md_2_4() {
    let down = resolve_destination(Direction::Down, CharacterAction::Stand, 0, 100, 50, false);
    assert_eq!(
        down,
        Destination {
            slot: 0,
            left: 66,
            top: 32,
            mirror: false
        }
    );
    let right = resolve_destination(Direction::Right, CharacterAction::Stand, 0, 100, 50, false);
    assert_eq!(
        right,
        Destination {
            slot: 0,
            left: 84,
            top: 32,
            mirror: true
        }
    );

    // Walk step 2, slot 3.
    let down_walk = resolve_destination(Direction::Down, CharacterAction::Walk, 2, 100, 50, false);
    assert_eq!(
        down_walk,
        Destination {
            slot: 3,
            left: 74,
            top: 27,
            mirror: false
        }
    );
    let right_walk =
        resolve_destination(Direction::Right, CharacterAction::Walk, 2, 100, 50, false);
    assert_eq!(
        right_walk,
        Destination {
            slot: 3,
            left: 76,
            top: 27,
            mirror: true
        }
    );
    let up_walk = resolve_destination(Direction::Up, CharacterAction::Walk, 0, 100, 50, false);
    assert_eq!(
        up_walk,
        Destination {
            slot: 1,
            left: 60,
            top: 43,
            mirror: true
        }
    );
    let left_walk = resolve_destination(Direction::Left, CharacterAction::Walk, 0, 100, 50, false);
    assert_eq!(
        left_walk,
        Destination {
            slot: 1,
            left: 90,
            top: 43,
            mirror: false
        }
    );

    // Melee attack frame 0 (slot 5) and frames 1..=3 (slot 6).
    let melee0 = resolve_destination(Direction::Down, CharacterAction::Attack, 0, 100, 50, false);
    assert_eq!(melee0.slot, 5);
    assert_eq!((melee0.left, melee0.top), (66, 32));
    let melee_down =
        resolve_destination(Direction::Down, CharacterAction::Attack, 1, 100, 50, false);
    assert_eq!(
        melee_down,
        Destination {
            slot: 6,
            left: 60,
            top: 33,
            mirror: false
        }
    );
    let melee_left =
        resolve_destination(Direction::Left, CharacterAction::Attack, 1, 100, 50, false);
    assert_eq!(
        melee_left,
        Destination {
            slot: 6,
            left: 60,
            top: 31,
            mirror: false
        }
    );
    let melee_up = resolve_destination(Direction::Up, CharacterAction::Attack, 1, 100, 50, false);
    assert_eq!(
        melee_up,
        Destination {
            slot: 6,
            left: 90,
            top: 31,
            mirror: true
        }
    );
    let melee_right =
        resolve_destination(Direction::Right, CharacterAction::Attack, 1, 100, 50, false);
    assert_eq!(
        melee_right,
        Destination {
            slot: 6,
            left: 90,
            top: 33,
            mirror: true
        }
    );

    // Ranged attack frames 1,2: slot 10 with its extra Left/Up adjustments.
    let ranged_down =
        resolve_destination(Direction::Down, CharacterAction::Attack, 1, 100, 50, true);
    assert_eq!(
        ranged_down,
        Destination {
            slot: 10,
            left: 60,
            top: 33,
            mirror: false
        }
    );
    let ranged_left =
        resolve_destination(Direction::Left, CharacterAction::Attack, 1, 100, 50, true);
    assert_eq!(
        ranged_left,
        Destination {
            slot: 10,
            left: 62,
            top: 32,
            mirror: false
        }
    );
    let ranged_up = resolve_destination(Direction::Up, CharacterAction::Attack, 1, 100, 50, true);
    assert_eq!(
        ranged_up,
        Destination {
            slot: 10,
            left: 88,
            top: 32,
            mirror: true
        }
    );
    let ranged_right =
        resolve_destination(Direction::Right, CharacterAction::Attack, 1, 100, 50, true);
    assert_eq!(
        ranged_right,
        Destination {
            slot: 10,
            left: 90,
            top: 33,
            mirror: true
        }
    );
    // Ranged steps 0 and 3 draw standing slot 0.
    let ranged_zero =
        resolve_destination(Direction::Down, CharacterAction::Attack, 0, 100, 50, true);
    assert_eq!(ranged_zero.slot, 0);
    let ranged_three =
        resolve_destination(Direction::Down, CharacterAction::Attack, 3, 100, 50, true);
    assert_eq!(ranged_three.slot, 0);

    // Cast slots 7 for steps 0..=2, standing slot 0 for step 3.
    let cast = resolve_destination(Direction::Right, CharacterAction::Cast, 1, 100, 50, false);
    assert_eq!(
        cast,
        Destination {
            slot: 7,
            left: 84,
            top: 32,
            mirror: true
        }
    );
    let cast_end = resolve_destination(Direction::Down, CharacterAction::Cast, 3, 100, 50, false);
    assert_eq!(cast_end.slot, 0);

    // Sitting on floor (slot 9) and chair (slot 8).
    let floor = resolve_destination(
        Direction::Down,
        CharacterAction::SitFloor,
        0,
        100,
        50,
        false,
    );
    assert_eq!(
        floor,
        Destination {
            slot: 9,
            left: 66,
            top: 45,
            mirror: false
        }
    );
    let floor_up = resolve_destination(Direction::Up, CharacterAction::SitFloor, 0, 100, 50, false);
    assert_eq!(
        floor_up,
        Destination {
            slot: 9,
            left: 84,
            top: 48,
            mirror: true
        }
    );
    let chair = resolve_destination(
        Direction::Down,
        CharacterAction::SitChair,
        0,
        100,
        50,
        false,
    );
    assert_eq!(
        chair,
        Destination {
            slot: 8,
            left: 66,
            top: 40,
            mirror: false
        }
    );
    let chair_up = resolve_destination(Direction::Up, CharacterAction::SitChair, 0, 100, 50, false);
    assert_eq!(
        chair_up,
        Destination {
            slot: 8,
            left: 84,
            top: 42,
            mirror: true
        }
    );
}

#[test]
fn character_layer_rules_for_ranged_hair_hats_shields_and_sitting() {
    // Ranged weapon 42 (Bow): Attack steps 1,2 draw RangedAttack slot 10,
    // steps 0,3 draw standing.
    let bow = Equipment {
        weapon: Some(DollGraphic::new(42)),
        ..Equipment::none()
    };
    let appearance = Appearance::new(Gender::Female);
    let (_, slot, layers) = character_sheet_layers(
        &appearance,
        &bow,
        Direction::Down,
        CharacterAction::Attack,
        1,
    );
    assert_eq!(slot, 10);
    assert_eq!(
        layers,
        vec![
            // W = 100*42+1 = 4201; W+17 = 4218, FemaleWeapons = gfx018.
            expected_layer(10, 18, 4218, None, (0, 0), false),
            expected_layer(10, 8, 107, Some(IRect::new(0, 0, 25, 58)), (30, 19), false),
        ]
    );
    let (_, slot, layers) = character_sheet_layers(
        &appearance,
        &bow,
        Direction::Down,
        CharacterAction::Attack,
        0,
    );
    assert_eq!(slot, 0);
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].resource, 4201);
    assert_eq!(layers[1].resource, 101);

    // Hat 16 (BlackHood) hides hair: no hair layers at all.
    let hair = Appearance {
        gender: Gender::Female,
        skin: 0,
        hair_style: 1,
        hair_color: 0,
    };
    let hidden_hat = Equipment {
        hat: Some(DollGraphic::new(16)),
        ..Equipment::none()
    };
    let (_, _, layers) = character_sheet_layers(
        &hair,
        &hidden_hat,
        Direction::Down,
        CharacterAction::Stand,
        0,
    );
    assert!(layers.iter().all(|layer| layer.gfx != 10), "{layers:?}");
    // T = 10*16+91 = 251.
    assert!(
        layers
            .iter()
            .any(|layer| layer.gfx == 16 && layer.resource == 251 && layer.pixel_keyed)
    );

    // Hat 7 (FirstHairOverHat) draws hair base, then body, then hat, then
    // late hair top (H+1 = 102) after the hat.
    let over_hat = Equipment {
        hat: Some(DollGraphic::new(7)),
        ..Equipment::none()
    };
    let (_, _, layers) =
        character_sheet_layers(&hair, &over_hat, Direction::Down, CharacterAction::Stand, 0);
    let hat_at = layers
        .iter()
        .position(|layer| layer.gfx == 16 && layer.resource == 161)
        .expect("hat layer");
    let late_hair_at = layers
        .iter()
        .position(|layer| layer.gfx == 10 && layer.resource == 102)
        .expect("late hair top");
    assert!(late_hair_at > hat_at, "{layers:?}");
    assert!(
        layers
            .iter()
            .any(|layer| layer.gfx == 10 && layer.resource == 101)
    );

    // Shield 10 (GoodWings) is a back item: front sheet gets S at (18,0)
    // before the weapon, no normal held shield.
    let back_shield = Equipment {
        shield: Some(DollGraphic::new(10)),
        ..Equipment::none()
    };
    let (_, _, layers) = character_sheet_layers(
        &appearance,
        &back_shield,
        Direction::Down,
        CharacterAction::Stand,
        0,
    );
    // S = 50*10+51 = 551.
    assert_eq!(layers[0].resource, 551);
    assert_eq!(layers[0].offset, (18, 0));
    assert!(!layers.iter().any(|layer| layer.offset == (19, 34)));
    // Standing on the back sheet: S+1 at (18,0) is drawn after the body.
    let (side, _, back_layers) = character_sheet_layers(
        &appearance,
        &back_shield,
        Direction::Left,
        CharacterAction::Stand,
        0,
    );
    assert_eq!(side, SheetSide::Back);
    assert!(
        back_layers
            .iter()
            .any(|layer| layer.resource == 552 && layer.offset == (18, 0))
    );

    // Sitting never draws a weapon or a held (normal) shield.
    let armed = Equipment {
        weapon: Some(DollGraphic::new(5)),
        shield: Some(DollGraphic::new(2)),
        ..Equipment::none()
    };
    for (action, slot) in [
        (CharacterAction::SitFloor, 9u8),
        (CharacterAction::SitChair, 8),
    ] {
        let (_, got_slot, layers) =
            character_sheet_layers(&appearance, &armed, Direction::Down, action, 0);
        assert_eq!(got_slot, slot);
        assert!(
            !layers
                .iter()
                .any(|layer| layer.gfx == 18 || layer.gfx == 20),
            "{layers:?}"
        );
    }

    // Kind skin 8 draws the kind sheet (gfx008 res109) before the body on
    // the front sheet and after it on the back sheet.
    let kind = Appearance {
        gender: Gender::Female,
        skin: 8,
        hair_style: 1,
        hair_color: 0,
    };
    let (_, _, front_layers) = character_sheet_layers(
        &kind,
        &Equipment::none(),
        Direction::Down,
        CharacterAction::Stand,
        0,
    );
    assert_eq!(front_layers[0].gfx, 8);
    assert_eq!(front_layers[0].resource, 109);
    assert_eq!(front_layers[0].crop, Some(IRect::new(0, 0, 24, 43)));
    assert_eq!(front_layers[0].offset, (39, 17));
    let (_, _, back_layers) = character_sheet_layers(
        &kind,
        &Equipment::none(),
        Direction::Left,
        CharacterAction::Stand,
        0,
    );
    assert_eq!(back_layers.last().unwrap().resource, 109);
    assert_eq!(
        back_layers.last().unwrap().crop,
        Some(IRect::new(24, 0, 24, 43))
    );
}

#[test]
fn doll_from_item_reads_schema_roles_and_presets_declare_them() {
    for preset in presets::preset_names() {
        let schema = presets::load_table(preset, "items").expect("items schema");
        let field = schema
            .fields
            .iter()
            .find(|field| field.role(&Role::DollGraphic))
            .expect("doll_graphic role");
        assert_eq!(field.name, "spec1", "preset {preset}");
        assert_eq!(
            schema.enum_attr_str("ItemType", "Armor", "doll_field"),
            Some("spec1"),
            "preset {preset} Armor doll_field attribute"
        );
        assert_eq!(
            schema.enum_attr_str("ItemType", "Armor", "gender_field"),
            Some("spec2"),
            "preset {preset} Armor gender_field attribute"
        );
    }

    let schema: Schema = presets::load_table("0.3.x", "items").expect("items schema");
    let mut record = Record::new();
    record.insert("type".to_owned(), Value::Enum("Armor".to_owned()));
    record.insert("spec1".to_owned(), Value::Int(3));
    assert_eq!(
        doll_from_item(&record, &schema, EquipSlot::Armor),
        Some(DollGraphic {
            value: 3,
            slot: Some(EquipSlot::Armor)
        })
    );
    for (type_name, slot) in [
        ("Weapon", EquipSlot::Weapon),
        ("Shield", EquipSlot::Shield),
        ("Hat", EquipSlot::Hat),
        ("Boots", EquipSlot::Boots),
    ] {
        record.insert("type".to_owned(), Value::Enum(type_name.to_owned()));
        let doll = doll_from_item(&record, &schema, slot).expect("equipment doll");
        assert_eq!(doll.slot, Some(slot));
        assert_eq!(doll.value, 3);
    }
    record.insert("type".to_owned(), Value::Enum("General".to_owned()));
    assert_eq!(doll_from_item(&record, &schema, EquipSlot::Armor), None);
    record.shift_remove("spec1");
    record.insert("type".to_owned(), Value::Enum("Armor".to_owned()));
    assert_eq!(doll_from_item(&record, &schema, EquipSlot::Armor), None);
}

#[test]
fn actor_preview_builds_centred_scene_with_clear_colour() {
    let preview = ActorPreview::new(160, 120);
    assert_eq!(preview.anchor, (80 - 32, 60 - 16));
    assert_eq!(preview.clear, Some(CLIENT_CLEAR));

    let appearance = Appearance::new(Gender::Female);
    let actor_source = MemoryBitmapSource::new();
    let scene = preview.character_scene(
        appearance,
        Equipment::none(),
        Direction::Down,
        CharacterAction::Stand,
        0,
        &actor_source,
    );
    assert_eq!(scene.clear, Some(CLIENT_CLEAR));
    assert_eq!(
        scene.sprites,
        character_sprites(
            appearance,
            Equipment::none(),
            Direction::Down,
            CharacterAction::Stand,
            0,
            preview.anchor,
            &actor_source
        )
    );

    let mut npc_source = MemoryBitmapSource::new();
    npc_source.insert(
        BitmapRef::new(21, 101),
        Rgba8::filled(23, 23, [10, 10, 10, 255]),
    );
    let npc = preview.npc_scene(1, Direction::Left, NpcAction::Stand, 0, None, &npc_source);
    assert_eq!(npc.clear, Some(CLIENT_CLEAR));
    assert_eq!(
        npc.sprites,
        npc_sprites(
            1,
            Direction::Left,
            NpcAction::Stand,
            0,
            preview.anchor,
            None,
            &npc_source
        )
    );

    let custom = ActorPreview::with_anchor(64, 96, (10, 20)).with_clear(Some([1, 2, 3]));
    let custom_scene = custom.scene(Vec::new());
    assert_eq!(custom_scene.clear, Some([1, 2, 3]));
    assert!(custom_scene.sprites.is_empty());

    // Convenience wrappers carry the same clear colour.
    let scene = npc_scene(
        1,
        Direction::Down,
        NpcAction::Stand,
        0,
        (0, 0),
        None,
        &npc_source,
    );
    assert_eq!(scene.clear, Some(CLIENT_CLEAR));
    let scene = character_scene(
        appearance,
        Equipment::none(),
        Direction::Down,
        CharacterAction::Stand,
        0,
        (0, 0),
        &actor_source,
    );
    assert_eq!(scene.clear, Some(CLIENT_CLEAR));
}

#[test]
fn clock_action_frame_helpers_match_clock_rs() {
    // `Clock` passes are every 20 fast ticks (120 ms); action steps are the
    // four visible passes after start (`docs/rendering/actors.md` §1.4, §2.5).
    let clock = Clock::from_ticks(20);
    // Pass 1 has raw idle_frame 1 (> 1 is false, so sheet frame 0); pass 2
    // (tick 40) has raw 2 and draws sheet frame 1.
    assert_eq!(npc_frame_for(clock, 22, NpcAction::Stand, 0), Some(0));
    let idle_clock = Clock::from_ticks(40);
    assert_eq!(npc_frame_for(idle_clock, 22, NpcAction::Stand, 0), Some(1));
    assert_eq!(
        npc_frame_for(idle_clock, 22, NpcAction::Stand, 0),
        Some(idle_clock.npc_idle_frame(true))
    );
    assert_eq!(npc_frame_for(idle_clock, 1, NpcAction::Stand, 0), Some(0));
    assert_eq!(
        npc_frame_for(clock, 1, NpcAction::Walk, 0),
        clock.npc_walk_frame(0)
    );
    assert_eq!(
        npc_frame_for(clock, 1, NpcAction::Attack, 0),
        clock.npc_attack_frame(0)
    );
    assert_eq!(
        npc_frame_for(clock, 1, NpcAction::AltAttack, 0),
        clock.npc_alt_attack_frame(0)
    );
    assert_eq!(
        npc_frame_for(Clock::from_ticks(100), 1, NpcAction::Walk, 0),
        None
    );

    let clock = Clock::from_ticks(60);
    assert_eq!(
        character_frame_for(clock, CharacterAction::Stand, 0),
        Some(0)
    );
    assert_eq!(
        character_frame_for(clock, CharacterAction::SitFloor, 0),
        Some(0)
    );
    assert_eq!(
        character_frame_for(clock, CharacterAction::SitChair, 0),
        Some(0)
    );
    assert_eq!(
        character_frame_for(clock, CharacterAction::Walk, 0),
        Some(2)
    );
    assert_eq!(
        character_frame_for(clock, CharacterAction::Attack, 0),
        Some(2)
    );
    assert_eq!(
        character_frame_for(clock, CharacterAction::Ranged, 0),
        Some(2)
    );
    assert_eq!(
        character_frame_for(clock, CharacterAction::Cast, 0),
        Some(2)
    );
}

#[test]
fn rasteriser_pixel_keyed_uses_the_source_1_32_pixel() {
    // A 3x34 bitmap whose pixel (1,32) is the hat key colour [8,0,0], with a
    // black pixel that must remain visible (only the key is transparent).
    let mut pixels = vec![0u8; 3 * 34 * 4];
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.copy_from_slice(&[8, 0, 0, 255]);
    }
    let set = |pixels: &mut [u8], x: usize, y: usize, color: [u8; 4]| {
        let at = (y * 3 + x) * 4;
        pixels[at..at + 4].copy_from_slice(&color);
    };
    set(&mut pixels, 1, 32, [8, 0, 0, 255]); // key
    set(&mut pixels, 0, 0, [200, 100, 50, 255]); // visible
    set(&mut pixels, 2, 0, [0, 0, 0, 255]); // black, not the pixel key
    let mut source = MemoryBitmapSource::new();
    source.insert(
        BitmapRef::new(15, 101),
        Rgba8 {
            width: 3,
            height: 34,
            pixels,
        },
    );
    let scene = Scene {
        sprites: vec![Sprite {
            src: BitmapRef::new(15, 101),
            src_rect: Some(IRect::new(0, 0, 3, 34)),
            dst: (0, 0),
            flip_x: false,
            blend: Blend::PixelKeyed,
        }],
        lines: Vec::new(),
        clear: Some([1, 2, 3]),
    };
    let image = rasterise(&scene, &source, 3, 34, Camera::identity());
    assert_eq!(image.pixel(0, 0), Some([200, 100, 50, 255]));
    assert_eq!(image.pixel(1, 0), Some([1, 2, 3, 255]));
    assert_eq!(image.pixel(2, 0), Some([0, 0, 0, 255]));
    // The key pixel itself is transparent.
    assert_eq!(image.pixel(1, 32), Some([1, 2, 3, 255]));
}

#[test]
fn synthetic_hat_black_pixels_cut_through_hair_and_key_pixels_leave_it() {
    // Female stand, hair style 1 / colour 0 -> hair base 101 (front/back
    // 101/103, top 102/104 on gfx010); hat doll 4 -> base 131 (front/back
    // 131/133 on gfx016); body gfx008 resource 101.
    let hair = [200, 120, 40, 255];
    let skin = [230, 180, 140, 255];
    let hat_art = [250, 240, 20, 255];
    let key = [8, 0, 0, 255];
    let background = [5, 10, 20];

    let mut source = MemoryBitmapSource::new();
    source.insert(BitmapRef::new(8, 101), Rgba8::filled(72, 58, skin));
    for resource in [101u32, 102, 103, 104] {
        source.insert(BitmapRef::new(10, resource), Rgba8::filled(40, 78, hair));
    }
    for resource in [131u32, 133] {
        let mut image = Rgba8::filled(40, 40, key);
        // Hat image local coordinates land in the 68x84 cell at offset (28,4).
        image.set_pixel(4, 10, [0, 0, 0, 255]); // black -> cuts hair away
        image.set_pixel(6, 10, hat_art); // opaque hat pixel
        image.set_pixel(8, 10, key); // key-colour hole -> hair stays
        source.insert(BitmapRef::new(16, resource), image);
    }
    let appearance = Appearance {
        gender: Gender::Female,
        skin: 0,
        hair_style: 1,
        hair_color: 0,
    };
    let equipment = Equipment {
        hat: Some(DollGraphic::new(4)),
        ..Equipment::none()
    };

    for direction in Direction::ALL {
        let mut scene = Scene::new();
        scene.clear = Some(background);
        let sprites = character_sprites(
            appearance,
            equipment,
            direction,
            CharacterAction::Stand,
            0,
            (100, 100),
            &source,
        );
        assert_eq!(sprites.len(), 1, "{direction:?}: one finished cell");
        let sprite = sprites[0];
        assert_eq!(sprite.blend, Blend::Keyed);
        assert_eq!(sprite.flip_x, direction.is_mirrored());
        assert_eq!(sprite.src_rect, None);
        let cell = source.pixels(sprite.src).expect("composed cell");
        assert_eq!((cell.width, cell.height), (68, 84));
        // The composed cell itself keeps the black pixels (the map blit keys
        // them out); hair/hat/key coordinates use cell local pixels.
        assert_eq!(cell.pixel(32, 14), Some([0, 0, 0, 255]));
        assert_eq!(cell.pixel(34, 14), Some(hat_art));
        assert_eq!(cell.pixel(36, 14), Some(hair));

        scene.push(sprite);
        let image = rasterise(&scene, &source, 200, 200, Camera::identity());
        let at = |local_x: i32, local_y: i32| -> [u8; 4] {
            let x = if sprite.flip_x {
                sprite.dst.0 + (67 - local_x)
            } else {
                sprite.dst.0 + local_x
            };
            let y = sprite.dst.1 + local_y;
            image.pixel(x as u32, y as u32).expect("pixel in view")
        };
        assert_eq!(
            at(32, 14),
            [background[0], background[1], background[2], 255],
            "{direction:?}: black hat pixel cuts the hair away so the map shows"
        );
        assert_eq!(
            at(36, 14),
            hair,
            "{direction:?}: key-colored hat pixel leaves hair underneath"
        );
        assert_eq!(at(34, 14), hat_art, "{direction:?}: opaque hat pixel shows");
    }

    // Same layers on unchanged inputs reuse the cached cell; editing the hat
    // bitmap produces a fresh composed cell on the next frame.
    let first = character_sprites(
        appearance,
        equipment,
        Direction::Down,
        CharacterAction::Stand,
        0,
        (100, 100),
        &source,
    );
    let second = character_sprites(
        appearance,
        equipment,
        Direction::Down,
        CharacterAction::Stand,
        0,
        (100, 100),
        &source,
    );
    assert_eq!(
        first[0].src, second[0].src,
        "unchanged layers reuse the cell"
    );
    let mut edited = Rgba8::filled(40, 40, key);
    edited.set_pixel(4, 10, [0, 0, 0, 255]);
    edited.set_pixel(6, 10, [12, 34, 56, 255]);
    source.insert(BitmapRef::new(16, 131), edited);
    let third = character_sprites(
        appearance,
        equipment,
        Direction::Down,
        CharacterAction::Stand,
        0,
        (100, 100),
        &source,
    );
    assert_ne!(third[0].src, first[0].src, "edited layer rebuilds the cell");
    assert_eq!(
        source
            .pixels(third[0].src)
            .expect("rebuilt cell")
            .pixel(34, 14),
        Some([12, 34, 56, 255])
    );
}

// ---------------------------------------------------------------------------
// Real-data contact sheets (local goldens only; never committed)
// ---------------------------------------------------------------------------

const GREY: [u8; 3] = [96, 96, 96];
const DIAMOND: [u8; 4] = [215, 215, 80, 255];

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let counter = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "eostudio-render-actors-{label}-{}-{counter}",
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

fn walk_files(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("read test data directory")
        .map(|entry| entry.expect("entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            walk_files(root, &path, out);
        } else {
            let relative = path
                .strip_prefix(root)
                .expect("path under root")
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            out.push((relative, std::fs::read(&path).expect("read test data file")));
        }
    }
}

fn read_vanilla_tree(root: &Path) -> Vec<VanillaFile> {
    let mut files = Vec::new();
    walk_files(root, root, &mut files);
    files.sort_by(|left, right| left.0.cmp(&right.0));
    files
        .into_iter()
        .map(|(path, bytes)| VanillaFile { path, bytes })
        .collect()
}

fn read_client_tree(root: &Path) -> Vec<ClientFile> {
    let mut files = Vec::new();
    walk_files(root, root, &mut files);
    files.sort_by(|left, right| left.0.cmp(&right.0));
    files
        .into_iter()
        .map(|(path, bytes)| ClientFile { path, bytes })
        .collect()
}

fn slot_gfx(slot: EquipSlot, gender: Gender) -> u16 {
    match (slot, gender) {
        (EquipSlot::Weapon, Gender::Male) => 17,
        (EquipSlot::Weapon, Gender::Female) => 18,
        (EquipSlot::Shield, Gender::Male) => 19,
        (EquipSlot::Shield, Gender::Female) => 20,
        (EquipSlot::Armor, Gender::Male) => 13,
        (EquipSlot::Armor, Gender::Female) => 14,
        (EquipSlot::Hat, Gender::Male) => 15,
        (EquipSlot::Hat, Gender::Female) => 16,
        (EquipSlot::Boots, Gender::Male) => 11,
        (EquipSlot::Boots, Gender::Female) => 12,
    }
}

fn choose_full_equipment(project: &Project, source: &ProjectBitmapSource) -> Equipment {
    let schema = project.schema("items").expect("items schema");
    let items = project.tables.get("items").expect("items table");
    let slots = [
        (EquipSlot::Armor, 21u32),
        (EquipSlot::Boots, 15),
        (EquipSlot::Hat, 2),
        (EquipSlot::Weapon, 18),
        (EquipSlot::Shield, 15),
    ];
    let mut equipment = Equipment::none();
    for (slot, max_add) in slots {
        let (scale, offset) = match slot {
            EquipSlot::Weapon => (100, 1),
            EquipSlot::Shield | EquipSlot::Armor => (50, 51),
            EquipSlot::Hat => (10, 91),
            EquipSlot::Boots => (40, 61),
        };
        let mut chosen = None;
        // Prefer a visible hair layer with the hat, a melee weapon (so the
        // sheet exercises the melee Attack2 layers) and a held shield; fall
        // back to any usable item for the slot.
        let type_field = schema
            .fields
            .iter()
            .find(|field| field.role(&Role::ItemType))
            .expect("item type field");
        for prefer in [true, false] {
            for (key, record) in items {
                let paperdoll = schema
                    .field_enum_attr(type_field, record, "paperdoll")
                    .and_then(|value| value.as_str())
                    .and_then(eostudio_core::gfx_lib::SheetKind::from_paperdoll_name);
                let Some(item_slot) = paperdoll.and_then(EquipSlot::from_sheet_kind) else {
                    continue;
                };
                if item_slot != slot {
                    continue;
                }
                let Some(doll) = doll_from_item(record, schema, item_slot) else {
                    continue;
                };
                if prefer {
                    let preferred = match slot {
                        EquipSlot::Hat => !doll.hair_hidden(),
                        EquipSlot::Weapon => !doll.is_ranged_weapon(),
                        EquipSlot::Shield => !doll.back_shield(),
                        _ => true,
                    };
                    if !preferred {
                        continue;
                    }
                }
                let Some(base) = doll
                    .value
                    .checked_mul(scale)
                    .and_then(|value| value.checked_add(offset))
                else {
                    continue;
                };
                if !(101..=10_000).contains(&base) {
                    continue;
                }
                let base = base as u32;
                let available = [Gender::Female, Gender::Male].into_iter().all(|gender| {
                    let gfx = slot_gfx(slot, gender);
                    source.size(BitmapRef::new(gfx, base)).is_some()
                        && source
                            .size(BitmapRef::new(gfx, base.saturating_add(max_add)))
                            .is_some()
                });
                if available {
                    eprintln!(
                        "R3 contact sheet: {slot:?} uses item `{key}` doll={} base={base}",
                        doll.value
                    );
                    chosen = Some(doll);
                    break;
                }
            }
            if chosen.is_some() {
                break;
            }
        }
        let doll = chosen.unwrap_or_else(|| panic!("no usable {slot:?} item in the test project"));
        match slot {
            EquipSlot::Armor => equipment.armor = Some(doll),
            EquipSlot::Boots => equipment.boots = Some(doll),
            EquipSlot::Hat => equipment.hat = Some(doll),
            EquipSlot::Weapon => equipment.weapon = Some(doll),
            EquipSlot::Shield => equipment.shield = Some(doll),
        }
    }
    equipment
}

fn draw_line(image: &mut Rgba8, (x0, y0): (i32, i32), (x1, y1): (i32, i32), color: [u8; 4]) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let (mut x, mut y) = (x0, y0);
    loop {
        if x >= 0 && y >= 0 {
            image.set_pixel(x as u32, y as u32, color);
        }
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

fn draw_tile_diamond(image: &mut Rgba8, anchor: (i32, i32)) {
    let (x, y) = anchor;
    let top = (x + 32, y);
    let right = (x + 64, y + 16);
    let bottom = (x + 32, y + 32);
    let left = (x, y + 16);
    draw_line(image, left, top, DIAMOND);
    draw_line(image, top, right, DIAMOND);
    draw_line(image, right, bottom, DIAMOND);
    draw_line(image, bottom, left, DIAMOND);
}

fn blit_into(dst: &mut Rgba8, src: &Rgba8, x0: u32, y0: u32) {
    for y in 0..src.height {
        for x in 0..src.width {
            if let Some(pixel) = src.pixel(x, y) {
                dst.set_pixel(x0 + x, y0 + y, pixel);
            }
        }
    }
}

fn save_png(image: &Rgba8, path: &Path) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create contact sheet directory");
    }
    let encoded = eostudio_egf::png::encode_png(&eostudio_egf::bitmap::Rgba8Image {
        width: image.width,
        height: image.height,
        pixels: image.pixels.clone(),
    })
    .expect("encode contact sheet PNG");
    std::fs::write(path, encoded).expect("write contact sheet PNG");
}

#[test]
fn real_data_npc_and_character_contact_sheets() {
    let Some(root) = eostudio_testdata::path() else {
        eprintln!(
            "skipping real_data_npc_and_character_contact_sheets: EOSTUDIO_TESTDATA/testdata is missing"
        );
        return;
    };
    let server = root.join("server");
    let client_dir = root.join("client");
    if !server.is_dir() || !client_dir.is_dir() {
        eprintln!("skipping real_data_npc_and_character_contact_sheets: test data is incomplete");
        return;
    }

    let temp = TempDir::new("contact");
    let mut project =
        Project::from_preset("0.0.28", "R3 actors contact sheet").expect("create preset project");
    vanilla::import(&read_vanilla_tree(&server), &mut project)
        .expect("import vanilla server test data");
    client::import(&read_client_tree(&client_dir), &mut project)
        .expect("import vanilla client test data");
    let project_root = temp.path.to_string_lossy().into_owned();
    project
        .save(&NativeFs, &project_root)
        .expect("save temp test project");
    let loaded = Project::load(&NativeFs, &project_root).expect("load temp test project");
    let fs: Arc<dyn Fs> = Arc::new(NativeFs);
    let source = ProjectBitmapSource::new(loaded, fs, project_root);

    // ---- NPC contact sheet ------------------------------------------------
    const NPC_CELL_W: u32 = 240;
    const NPC_CELL_H: u32 = 240;
    const NPC_STATES: [(NpcAction, u8); 7] = [
        (NpcAction::Stand, 0),
        (NpcAction::Walk, 0),
        (NpcAction::Walk, 1),
        (NpcAction::Walk, 2),
        (NpcAction::Walk, 3),
        (NpcAction::Attack, 0),
        (NpcAction::Attack, 1),
    ];
    // Variety: tiny, small, tall, large, boss-sized and tall.
    const NPC_GRAPHICS: [i64; 6] = [1, 2, 21, 50, 107, 134];
    let npc_rows = NPC_GRAPHICS.len() * 4;
    let mut npc_sheet = Rgba8::filled(
        NPC_CELL_W * NPC_STATES.len() as u32,
        NPC_CELL_H * npc_rows as u32,
        [GREY[0], GREY[1], GREY[2], 255],
    );
    let npc_anchor = (NPC_CELL_W as i32 / 2 - 31, NPC_CELL_H as i32 / 2 + 50);
    let npc_preview =
        ActorPreview::with_anchor(NPC_CELL_W, NPC_CELL_H, npc_anchor).with_clear(Some(GREY));
    for (graphic_index, graphic) in NPC_GRAPHICS.into_iter().enumerate() {
        for (direction_index, direction) in Direction::ALL.into_iter().enumerate() {
            let row = graphic_index * 4 + direction_index;
            for (state_index, (action, frame)) in NPC_STATES.iter().enumerate() {
                let scene =
                    npc_preview.npc_scene(graphic, direction, *action, *frame, None, &source);
                let mut cell =
                    rasterise(&scene, &source, NPC_CELL_W, NPC_CELL_H, Camera::identity());
                draw_tile_diamond(&mut cell, npc_anchor);
                blit_into(
                    &mut npc_sheet,
                    &cell,
                    state_index as u32 * NPC_CELL_W,
                    row as u32 * NPC_CELL_H,
                );
            }
        }
    }
    save_png(&npc_sheet, &crate::tests::review_dir().join("npcs.png"));
    assert_local_golden("actors_npcs", &npc_sheet);

    // ---- Character contact sheet -----------------------------------------
    const CHAR_CELL_W: u32 = 120;
    const CHAR_CELL_H: u32 = 140;
    const CHAR_ACTIONS: [(CharacterAction, u8); 10] = [
        (CharacterAction::Stand, 0),
        (CharacterAction::Walk, 0),
        (CharacterAction::Walk, 1),
        (CharacterAction::Walk, 2),
        (CharacterAction::Walk, 3),
        (CharacterAction::Attack, 0),
        (CharacterAction::Attack, 1),
        (CharacterAction::Cast, 0),
        (CharacterAction::SitFloor, 0),
        (CharacterAction::SitChair, 0),
    ];
    let equipment = choose_full_equipment(source.project(), &source);
    let variants: [(i64, i64, bool); 5] = [
        (1, 0, false), // no equipment
        (1, 0, true),  // full equipment
        (4, 2, false),
        (9, 4, false),
        (14, 6, false),
    ];
    let char_rows = variants.len() * 2 * 4;
    let mut char_sheet = Rgba8::filled(
        CHAR_CELL_W * CHAR_ACTIONS.len() as u32,
        CHAR_CELL_H * char_rows as u32,
        [GREY[0], GREY[1], GREY[2], 255],
    );
    let char_anchor = (CHAR_CELL_W as i32 / 2 - 32, CHAR_CELL_H as i32 / 2 + 8);
    let char_preview =
        ActorPreview::with_anchor(CHAR_CELL_W, CHAR_CELL_H, char_anchor).with_clear(Some(GREY));
    let mut row = 0usize;
    for (hair_style, hair_color, full) in variants {
        for gender in [Gender::Female, Gender::Male] {
            for direction in Direction::ALL {
                let appearance = Appearance {
                    gender,
                    skin: 0,
                    hair_style,
                    hair_color,
                };
                let equipped = if full { equipment } else { Equipment::none() };
                for (action_index, (action, frame)) in CHAR_ACTIONS.iter().enumerate() {
                    let scene = char_preview
                        .character_scene(appearance, equipped, direction, *action, *frame, &source);
                    let cell = rasterise(
                        &scene,
                        &source,
                        CHAR_CELL_W,
                        CHAR_CELL_H,
                        Camera::identity(),
                    );
                    blit_into(
                        &mut char_sheet,
                        &cell,
                        action_index as u32 * CHAR_CELL_W,
                        row as u32 * CHAR_CELL_H,
                    );
                }
                row += 1;
            }
        }
    }
    save_png(
        &char_sheet,
        &crate::tests::review_dir().join("characters.png"),
    );
    assert_local_golden("actors_characters", &char_sheet);

    // ---- Real-data hat cut-out check ------------------------------------
    // Find a shipped hat item with pure black pixels and its `(1,32)` key
    // colour lying over hair on the composed front sheet cell. The black hat
    // pixels must cut through the hair so the map shows, never a black box.
    let project = source.project();
    let schema = project.schema("items").expect("items schema");
    let mut hat_values: Vec<i64> = Vec::new();
    if let Some(items) = project.tables.get("items") {
        for record in items.values() {
            let Some(kind) = project.item_paperdoll(record) else {
                continue;
            };
            let Some(slot) = EquipSlot::from_sheet_kind(kind) else {
                continue;
            };
            if slot != EquipSlot::Hat {
                continue;
            }
            let Some(doll) = doll_from_item(record, schema, slot) else {
                continue;
            };
            if doll.hair_hidden() || doll.hair_over_hat() {
                continue;
            }
            if !hat_values.contains(&doll.value) {
                hat_values.push(doll.value);
            }
        }
    }
    let appearance = Appearance {
        gender: Gender::Female,
        skin: 0,
        hair_style: 1,
        hair_color: 0,
    };
    let bald = Appearance {
        hair_style: 0,
        ..appearance
    };
    let anchor = (60, 60);
    let base_sprites = character_sprites(
        appearance,
        Equipment::none(),
        Direction::Down,
        CharacterAction::Stand,
        0,
        anchor,
        &source,
    );
    let base_cell = source
        .pixels(base_sprites[0].src)
        .expect("real base composed cell");
    let bald_sprites = character_sprites(
        bald,
        Equipment::none(),
        Direction::Down,
        CharacterAction::Stand,
        0,
        anchor,
        &source,
    );
    let bald_cell = source
        .pixels(bald_sprites[0].src)
        .expect("real bald composed cell");
    let mut real_found = None;
    for value in hat_values {
        let Some(hat_resource) = u32::try_from(10i64.saturating_mul(value).saturating_add(91)).ok()
        else {
            continue;
        };
        let Some(hat_image) = source.pixels(BitmapRef::new(16, hat_resource)) else {
            continue;
        };
        let key_color = source_pixel_key(&hat_image);
        if key_color == [0, 0, 0] {
            continue;
        }
        let equipment = Equipment {
            hat: Some(DollGraphic::with_slot(value, EquipSlot::Hat)),
            ..Equipment::none()
        };
        let sprites = character_sprites(
            appearance,
            equipment,
            Direction::Down,
            CharacterAction::Stand,
            0,
            anchor,
            &source,
        );
        let Some(cell) = source.pixels(sprites[0].src) else {
            continue;
        };
        let mut black_over_hair = None;
        let mut key_over_hair = None;
        for y in 0..84u32 {
            for x in 0..68u32 {
                let base = base_cell.pixel(x, y).expect("base pixel");
                let bare = bald_cell.pixel(x, y).expect("bald pixel");
                let with_hat = cell.pixel(x, y).expect("hat pixel");
                if base[..3] == [0, 0, 0] || base == bare {
                    continue;
                }
                if with_hat[..3] == [0, 0, 0] && black_over_hair.is_none() {
                    black_over_hair = Some((x, y));
                }
                if with_hat == base && key_over_hair.is_none() {
                    let lx = i32::try_from(x).unwrap_or(0) - 28;
                    let ly = i32::try_from(y).unwrap_or(0) - 4;
                    if lx >= 0
                        && ly >= 0
                        && let Some(source_pixel) = hat_image.pixel(lx as u32, ly as u32)
                        && source_pixel[..3] == key_color
                    {
                        key_over_hair = Some((x, y));
                    }
                }
            }
        }
        if let (Some(black), Some(key)) = (black_over_hair, key_over_hair) {
            real_found = Some((
                equipment,
                black,
                key,
                base_cell.pixel(key.0, key.1).unwrap(),
            ));
            break;
        }
    }
    let (hat_equipment, black_over_hair, key_over_hair, hair_color) =
        real_found.expect("a shipped hat with black and key-colored pixels over hair");
    for direction in [Direction::Down, Direction::Right] {
        let sprites = character_sprites(
            appearance,
            hat_equipment,
            direction,
            CharacterAction::Stand,
            0,
            anchor,
            &source,
        );
        assert_eq!(sprites.len(), 1);
        let sprite = sprites[0];
        assert_eq!(sprite.flip_x, direction.is_mirrored());
        let mut scene = Scene::new();
        scene.clear = Some([13, 17, 19]);
        scene.push(sprite);
        let image = rasterise(&scene, &source, 160, 140, Camera::identity());
        let sample = |local: (u32, u32)| -> [u8; 4] {
            let x = if sprite.flip_x {
                sprite.dst.0 + i32::try_from(67 - local.0).unwrap()
            } else {
                sprite.dst.0 + i32::try_from(local.0).unwrap()
            };
            let y = sprite.dst.1 + i32::try_from(local.1).unwrap();
            image.pixel(x as u32, y as u32).expect("real map pixel")
        };
        assert_eq!(
            sample(black_over_hair),
            [13, 17, 19, 255],
            "{direction:?}: real hat black cuts the hair away to the map"
        );
        assert_eq!(
            sample(key_over_hair),
            hair_color,
            "{direction:?}: real hat key color leaves hair underneath"
        );
    }
}

#[test]
fn npc_preview_sprites_fall_back_to_a_visible_frame_and_keep_wraith_alpha() {
    let mut source = MemoryBitmapSource::new();
    let base = 40 * 171 + 61;
    source.insert(
        BitmapRef::new(21, base),
        Rgba8::filled(45, 67, [0, 0, 0, 255]),
    );
    let mut art = Rgba8::filled(45, 67, [0, 0, 0, 255]);
    art.set_pixel(10, 10, [200, 200, 200, 255]);
    // Front attack frame R+12 and back attack frame R+14 are the first visible
    // frames for the front and back sheet sides.
    source.insert(BitmapRef::new(21, base + 12), art.clone());
    source.insert(BitmapRef::new(21, base + 14), art);

    // The faithful builder still returns the blank stand frame opaque.
    let faithful = npc_sprites(
        171,
        Direction::Down,
        NpcAction::Stand,
        0,
        (100, 200),
        None,
        &source,
    );
    assert_eq!(faithful[0].src, BitmapRef::new(21, base));
    assert_eq!(faithful[0].blend, Blend::Keyed);

    // Previews substitute the first visible frame and use the client's
    // translucent wraith alpha for standing/walking.
    let down = npc_preview_sprites(
        171,
        Direction::Down,
        NpcAction::Stand,
        0,
        (100, 200),
        None,
        &source,
    );
    assert_eq!(down[0].src, BitmapRef::new(21, base + 12));
    assert_eq!(down[0].blend, Blend::Alpha(NPC_PREVIEW_TRANSLUCENT_ALPHA));
    let left = npc_preview_sprites(
        171,
        Direction::Left,
        NpcAction::Stand,
        0,
        (100, 200),
        None,
        &source,
    );
    assert_eq!(left[0].src, BitmapRef::new(21, base + 14));
    assert_eq!(left[0].blend, Blend::Alpha(NPC_PREVIEW_TRANSLUCENT_ALPHA));
    // Attack frames are always opaque in the client's attack branches.
    let attack = npc_preview_sprites(
        171,
        Direction::Down,
        NpcAction::Attack,
        0,
        (100, 200),
        None,
        &source,
    );
    assert_eq!(attack[0].src, BitmapRef::new(21, base + 12));
    assert_eq!(attack[0].blend, Blend::Keyed);
    // An explicit alpha still overrides the default.
    let override_alpha = npc_preview_sprites(
        171,
        Direction::Down,
        NpcAction::Stand,
        0,
        (100, 200),
        Some(200),
        &source,
    );
    assert_eq!(override_alpha[0].blend, Blend::Alpha(200));
}
