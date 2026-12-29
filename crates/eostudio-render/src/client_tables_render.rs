//! Client-table wiring tests and the default-picture invariance check.
//!
//! The first revision records hashes of the renderer's default pictures before
//! the tables moved from code constants into `ClientTables`. The hashes stay
//! asserted so every default NPC pose, effect and outfit picture is unchanged.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::actors::{
    Appearance, CharacterAction, Direction, Equipment, Gender, NpcAction, character_sprites,
    npc_sprites_with_size,
};
use crate::effects::{EffectAnchor, EffectLayer, effect_sprites};
use crate::*;

use super::types::{ComposeCache, ComposeLayer};

struct SynthSource {
    images: Mutex<HashMap<BitmapRef, Arc<Rgba8>>>,
    composed: Mutex<ComposeCache>,
    tables: Option<Arc<eostudio_core::client_tables::ClientTables>>,
}

impl SynthSource {
    fn new() -> Self {
        Self {
            images: Mutex::new(HashMap::new()),
            composed: Mutex::new(ComposeCache::new()),
            tables: None,
        }
    }

    fn with_tables(mut self, tables: Arc<eostudio_core::client_tables::ClientTables>) -> Self {
        self.tables = Some(tables);
        self
    }

    fn dims(&self, r: BitmapRef) -> (u32, u32) {
        match r.gfx {
            21 => (40, 60),
            24 => (240, 40),
            8 => (450, 760),
            9..=20 => (300, 300),
            2 => (256, 256),
            _ => (128, 128),
        }
    }

    fn make(&self, r: BitmapRef) -> Arc<Rgba8> {
        let mut images = self.images.lock().unwrap();
        if let Some(image) = images.get(&r) {
            return image.clone();
        }
        let (width, height) = self.dims(r);
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        let id = r.id;
        for y in 0..height {
            for x in 0..width {
                let red = ((x * 7 + id * 13) % 200 + 40) as u8;
                let green = ((y * 5 + id * 3) % 200 + 40) as u8;
                let blue = (((x + y) * 3 + id) % 200 + 40) as u8;
                pixels.extend_from_slice(&[red, green, blue, 255]);
            }
        }
        let image = Arc::new(Rgba8 {
            width,
            height,
            pixels,
        });
        images.insert(r, image.clone());
        image
    }
}

impl BitmapSource for SynthSource {
    fn client_tables(&self) -> Arc<eostudio_core::client_tables::ClientTables> {
        self.tables
            .clone()
            .unwrap_or_else(eostudio_core::client_tables::defaults_03x_shared)
    }

    fn size(&self, r: BitmapRef) -> Option<(u32, u32)> {
        if let Some(size) = self.composed.lock().unwrap().size(r) {
            return Some(size);
        }
        Some(self.dims(r))
    }

    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        if let Some(image) = self.composed.lock().unwrap().pixels(r) {
            return Some(image);
        }
        Some(self.make(r))
    }

    fn compose_cell(&self, width: u32, height: u32, layers: &[ComposeLayer]) -> Option<BitmapRef> {
        let inputs: Vec<_> = layers.iter().map(|layer| self.pixels(layer.src)).collect();
        self.composed
            .lock()
            .unwrap()
            .resolve(width, height, layers, &inputs)
    }
}

fn hash_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn hash_i32(hash: u64, value: i32) -> u64 {
    hash_bytes(hash, &value.to_le_bytes())
}

fn hash_scene(mut hash: u64, scene: &Scene) -> u64 {
    for sprite in &scene.sprites {
        hash = hash_bytes(hash, &[sprite.src.gfx as u8]);
        hash = hash_i32(hash, sprite.src.id as i32);
        hash = hash_i32(hash, sprite.dst.0);
        hash = hash_i32(hash, sprite.dst.1);
        hash = hash_bytes(hash, &[u8::from(sprite.flip_x)]);
        hash = match sprite.blend {
            Blend::Keyed => hash_bytes(hash, &[0]),
            Blend::Half => hash_bytes(hash, &[1]),
            Blend::Alpha(alpha) => hash_bytes(hash, &[2, alpha]),
            Blend::PixelKeyed => hash_bytes(hash, &[3]),
        };
        if let Some(rect) = sprite.src_rect {
            for value in [rect.x, rect.y, rect.width, rect.height] {
                hash = hash_i32(hash, value);
            }
        }
    }
    hash
}

fn hash_rgba(mut hash: u64, image: &Rgba8) -> u64 {
    hash = hash_bytes(hash, &image.width.to_le_bytes());
    hash = hash_bytes(hash, &image.height.to_le_bytes());
    hash_bytes(hash, &image.pixels)
}

#[test]
fn default_client_tables_keep_every_existing_picture() {
    let source = SynthSource::new();
    // NPCs 1..=170 in every action, frame and direction.
    let mut npc_hash = 0xcbf29ce484222325u64;
    for graphic in 1..=170i64 {
        for direction in Direction::ALL {
            for (action, frames) in [
                (NpcAction::Stand, 2u8),
                (NpcAction::Walk, 4),
                (NpcAction::Attack, 4),
                (NpcAction::AltAttack, 4),
            ] {
                for frame in 0..frames {
                    let sprites = npc_sprites_with_size(
                        graphic,
                        direction,
                        action,
                        frame,
                        (100, 120),
                        None,
                        (40, 60),
                    );
                    npc_hash = hash_scene(
                        npc_hash,
                        &Scene {
                            sprites,
                            lines: Vec::new(),
                            clear: None,
                        },
                    );
                }
            }
        }
    }
    // All 34 known effects, every frame and layer, on actors and tiles.
    let mut effect_hash = 0xcbf29ce484222325u64;
    for graphic in 1..=34i64 {
        for frame in 0..15u32 {
            for layer in EffectLayer::ALL {
                for anchor in [
                    EffectAnchor::Actor((278, 134)),
                    EffectAnchor::Tile((278, 134)),
                ] {
                    let sprites = effect_sprites(graphic, frame, anchor, layer, &source);
                    effect_hash = hash_scene(
                        effect_hash,
                        &Scene {
                            sprites,
                            lines: Vec::new(),
                            clear: None,
                        },
                    );
                }
            }
        }
    }
    // A set of outfits across every action and direction.
    let mut outfit_hash = 0xcbf29ce484222325u64;
    let outfits = [
        (
            Appearance {
                gender: Gender::Female,
                skin: 0,
                hair_style: 1,
                hair_color: 0,
            },
            Equipment {
                armor: Some(DollGraphic::new(1)),
                boots: None,
                hat: None,
                weapon: None,
                shield: None,
            },
        ),
        (
            Appearance {
                gender: Gender::Male,
                skin: 1,
                hair_style: 2,
                hair_color: 2,
            },
            Equipment {
                armor: Some(DollGraphic::new(2)),
                boots: Some(DollGraphic::new(2)),
                hat: Some(DollGraphic::new(8)),
                weapon: Some(DollGraphic::new(24)),
                shield: Some(DollGraphic::new(10)),
            },
        ),
        (
            Appearance {
                gender: Gender::Male,
                skin: 8,
                hair_style: 3,
                hair_color: 1,
            },
            Equipment {
                armor: Some(DollGraphic::new(3)),
                boots: Some(DollGraphic::new(1)),
                hat: Some(DollGraphic::new(16)),
                weapon: Some(DollGraphic::new(42)),
                shield: Some(DollGraphic::new(2)),
            },
        ),
    ];
    for (appearance, equipment) in outfits {
        let mut appearance = appearance;
        if appearance.gender == Gender::Male {
            // use the male paperdoll libraries resources as well
            appearance.hair_style = 3;
        }
        for direction in Direction::ALL {
            for action in [
                CharacterAction::Stand,
                CharacterAction::Walk,
                CharacterAction::Attack,
                CharacterAction::Cast,
                CharacterAction::SitChair,
                CharacterAction::SitFloor,
                CharacterAction::Ranged,
            ] {
                for frame in 0..4u8 {
                    let sprites = character_sprites(
                        appearance,
                        equipment,
                        direction,
                        action,
                        frame,
                        (100, 100),
                        &source,
                    );
                    let scene = Scene {
                        sprites,
                        lines: Vec::new(),
                        clear: Some(CLIENT_CLEAR),
                    };
                    let image = rasterise(&scene, &source, 200, 180, Camera::identity());
                    outfit_hash = hash_rgba(outfit_hash, &image);
                }
            }
        }
    }
    eprintln!(
        "default picture hashes: npc={npc_hash:016x} effect={effect_hash:016x} outfit={outfit_hash:016x}"
    );
    assert_eq!(npc_hash, 0x012a268d76a7a9f5, "default NPC pictures changed");
    assert_eq!(
        effect_hash, 0xeecd4fd91cd221e1,
        "default effect pictures changed"
    );
    assert_eq!(
        outfit_hash, 0x2d83421d2e2a2179,
        "default outfit pictures changed"
    );
}

#[test]
fn edited_npc_and_effect_tables_change_the_scene_at_once() {
    use eostudio_core::client_tables::{ClientTables, PlaceId};
    let mut tables = ClientTables::defaults_03x();
    tables.npc[10].x = -40;
    tables.npc[10].y = -30;
    tables
        .places
        .iter_mut()
        .find(|p| p.id == PlaceId::NpcAnchor)
        .unwrap()
        .x = 50;
    let source = SynthSource::new().with_tables(std::sync::Arc::new(tables));
    let sprites = crate::actors::npc_sprites(
        11,
        Direction::Down,
        NpcAction::Stand,
        0,
        (0, 0),
        None,
        &source,
    );
    // anchor (50,40), left 50-20-40 = -10, top 40-60-30 = -50
    assert_eq!(sprites[0].dst, (-10, -50));

    let mut tables = ClientTables::defaults_03x();
    tables.effects[21].npc_offsets[0] = eostudio_core::client_tables::Point::new(7, 0);
    let source = SynthSource::new().with_tables(std::sync::Arc::new(tables));
    let sprites = effect_sprites(
        22,
        0,
        EffectAnchor::Npc((0, 0)),
        EffectLayer::Behind,
        &source,
    );
    assert_eq!(sprites.len(), 1);
    assert_eq!(sprites[0].dst, (14, -34));
}

#[test]
fn effects_21_and_23_do_not_lift_on_npcs() {
    let source = SynthSource::new();
    for graphic in [22i64, 24] {
        let actor = effect_sprites(
            graphic,
            0,
            EffectAnchor::Actor((0, 0)),
            EffectLayer::Behind,
            &source,
        );
        let npc = effect_sprites(
            graphic,
            0,
            EffectAnchor::Npc((0, 0)),
            EffectLayer::Behind,
            &source,
        );
        assert_eq!(actor.len(), 1);
        assert_eq!(npc.len(), 1);
        assert_eq!(npc[0].dst.1, actor[0].dst.1 + 114);
        assert_eq!(npc[0].dst.0, actor[0].dst.0);
    }
}

#[test]
fn player_effect_flicker_is_deterministic_from_the_clock() {
    use crate::effects::effect_sprites_with_clock;
    let source = SynthSource::new();
    // Heaven (effect id 21, graphic 22), behind and blend layers, frame 0.
    let even = Clock::from_ticks(0);
    let odd = Clock::from_ticks(20);
    let b0 = effect_sprites_with_clock(
        22,
        0,
        EffectAnchor::Actor((0, 0)),
        EffectLayer::Behind,
        &source,
        even,
    );
    let b1 = effect_sprites_with_clock(
        22,
        0,
        EffectAnchor::Actor((0, 0)),
        EffectLayer::Behind,
        &source,
        odd,
    );
    assert_eq!(b0.len(), 1);
    assert_eq!(b1.len(), 1);
    assert_ne!(b0[0].src_rect.unwrap().x, b1[0].src_rect.unwrap().x);
    let f0 = effect_sprites_with_clock(
        22,
        0,
        EffectAnchor::Actor((0, 0)),
        EffectLayer::Blend,
        &source,
        even,
    );
    let f1 = effect_sprites_with_clock(
        22,
        0,
        EffectAnchor::Actor((0, 0)),
        EffectLayer::Blend,
        &source,
        odd,
    );
    assert!(f0.is_empty() != f1.is_empty());
    // Only one parity draws the blend layer.
    // NPCs don't flicker; the same clock gives the same normal frame.
    let n0 = effect_sprites_with_clock(
        22,
        0,
        EffectAnchor::Npc((0, 0)),
        EffectLayer::Behind,
        &source,
        even,
    );
    let n1 = effect_sprites_with_clock(
        22,
        0,
        EffectAnchor::Npc((0, 0)),
        EffectLayer::Behind,
        &source,
        odd,
    );
    assert_eq!(n0[0].src_rect, n1[0].src_rect);
}

#[test]
fn weapon_swing_effect_and_health_bar_follow_the_tables() {
    use crate::effects::{
        HealthBarPose, HealthBarTarget, health_bar_sprites, swing_effect_sprites,
    };
    use eostudio_core::client_tables::{ClientConstant, ClientTables, PlaceId};
    let source = SynthSource::new();
    let swing = swing_effect_sprites(&source, 24, Direction::Left, (100, 200));
    assert_eq!(swing.len(), 1);
    assert_eq!(swing[0].src, BitmapRef::new(2, 140));
    assert_eq!(swing[0].src_rect, Some(IRect::new(58, 58, 58, 58)));
    assert_eq!(swing[0].dst, (100 - 11 - 4, 200 - 34 - 15));
    assert_eq!(swing[0].blend, Blend::Half);
    assert!(swing_effect_sprites(&source, 42, Direction::Down, (0, 0)).is_empty());

    let bars = health_bar_sprites(
        &source,
        HealthBarTarget::Npc,
        HealthBarPose::Normal,
        (300, 200),
        50,
        0,
    );
    assert_eq!(bars.len(), 3);
    assert_eq!(bars[0].src, BitmapRef::new(2, 158));
    assert_eq!(bars[0].src_rect, Some(IRect::new(0, 77, 40, 7)));
    assert_eq!(bars[0].blend, Blend::Half);
    assert_eq!(bars[0].dst, (300 - 17, 200 - 52));
    assert_eq!(bars[1].src_rect, Some(IRect::new(0, 28, 40, 7)));
    assert_eq!(bars[2].src_rect, Some(IRect::new(2, 37, 18, 3)));
    assert_eq!(bars[2].dst, (300 - 15, 200 - 50));

    let mut tables = ClientTables::defaults_03x();
    tables
        .places
        .iter_mut()
        .find(|p| p.id == PlaceId::PlayerHealthFloor)
        .unwrap()
        .y = -30;
    tables
        .constants
        .iter_mut()
        .find(|c| c.id == ClientConstant::HealthBarScalePercent)
        .unwrap()
        .value = 50;
    let source = SynthSource::new().with_tables(std::sync::Arc::new(tables));
    let player = health_bar_sprites(
        &source,
        HealthBarTarget::Player,
        HealthBarPose::Floor,
        (10, 20),
        10,
        0,
    );
    assert_eq!(player[0].dst, (10 - 9, 20 - 30));
    assert_eq!(player[2].src_rect.unwrap().width, 5);
    assert_eq!(player[2].src_rect.unwrap().y, 7 * 2 + 37);
}

#[test]
fn label_and_balloon_places_are_editable_and_gold_uses_the_table() {
    use crate::effects::{
        ground_item_resource_with_tables, item_name_position, npc_balloon_position,
        npc_name_position, player_balloon_position, player_name_position, player_text_position,
    };
    use eostudio_core::client_tables::{ClientTables, PlaceId};
    let mut tables = ClientTables::defaults_03x();
    assert_eq!(
        npc_name_position(&tables, (100, 100), 40, 30, 20),
        (100 + 28 - 13, 100 + 1 - 20 - 40)
    );
    assert_eq!(
        npc_balloon_position(&tables, (100, 100), 40, 30, 20),
        (100 + 24 - 15, 100 - 22 - 20 - 40)
    );
    assert_eq!(
        player_name_position(&tables, (100, 100), 1, 30, 20),
        (100 + 28 - 13, 100 - 44 - 20 - 2)
    );
    assert_eq!(
        player_text_position(&tables, (100, 100), 0, 30, 20),
        (100 + 30 - 13, 100 - 50 - 20)
    );
    assert_eq!(
        player_balloon_position(&tables, (100, 100), 1, 30, 20),
        (100 + 24 - 15, 100 - 58 - 20 - 2)
    );
    assert_eq!(
        item_name_position(&tables, (100, 100), 30, 20),
        (100 + 28 - 13, 100 + 1 - 20)
    );
    tables
        .places
        .iter_mut()
        .find(|p| p.id == PlaceId::NpcName)
        .unwrap()
        .x = 400;
    assert_eq!(
        npc_name_position(&tables, (100, 100), 40, 30, 20).0,
        100 + 400 - 13
    );
    tables.gold[0].graphic = 200;
    assert_eq!(
        ground_item_resource_with_tables(&tables, 35, 1, true),
        Some(501)
    );
}

#[test]
fn character_screen_and_hat_shield_edits_change_the_character_scene() {
    use crate::actors::{
        Appearance, CharacterAction, Direction, Equipment, Gender, character_sprites,
    };
    use eostudio_core::client_tables::{ClientTables, HatHair, PlaceId};
    let source = SynthSource::new();
    let appearance = Appearance {
        gender: Gender::Female,
        skin: 0,
        hair_style: 1,
        hair_color: 0,
    };
    let equipment = Equipment::none();
    let base = character_sprites(
        appearance,
        equipment,
        Direction::Down,
        CharacterAction::Stand,
        0,
        (100, 100),
        &source,
    );
    assert_eq!(base.len(), 1);

    let mut tables = ClientTables::defaults_03x();
    tables
        .places
        .iter_mut()
        .find(|p| p.id == PlaceId::CharacterAnchor)
        .unwrap()
        .x = 50;
    tables
        .screen
        .iter_mut()
        .find(|r| r.action == eostudio_core::client_tables::ScreenAction::Stand && r.direction == 0)
        .unwrap()
        .x = -40;
    let source = SynthSource::new().with_tables(std::sync::Arc::new(tables.clone()));
    let moved = character_sprites(
        appearance,
        equipment,
        Direction::Down,
        CharacterAction::Stand,
        0,
        (100, 100),
        &source,
    );
    assert_eq!(moved[0].dst, (base[0].dst.0 + 27 - 6, base[0].dst.1));

    // Hat mode and shield back flag are table-driven.
    tables.hats[3].hair = HatHair::Hidden;
    let source = SynthSource::new().with_tables(std::sync::Arc::new(tables));
    let mut eq = Equipment::none();
    eq.hat = Some(DollGraphic::new(4));
    let sprites = character_sprites(
        appearance,
        eq,
        Direction::Down,
        CharacterAction::Stand,
        0,
        (100, 100),
        &source,
    );
    assert_eq!(sprites.len(), 1, "hat still composes into the cell");
}

#[test]
fn outfit_pictures_are_the_old_ones_moved_up_and_left_by_the_view_clip() {
    use crate::actors::{
        Appearance, CharacterAction, Direction, Equipment, Gender, character_sprites,
    };
    use eostudio_core::client_tables::{ClientTables, PlaceId};
    use std::sync::Arc;

    let mut old_tables = ClientTables::defaults_03x();
    old_tables
        .places
        .iter_mut()
        .find(|place| place.id == PlaceId::CharacterAnchor)
        .unwrap()
        .x = 32;
    old_tables
        .places
        .iter_mut()
        .find(|place| place.id == PlaceId::CharacterAnchor)
        .unwrap()
        .y = -32;
    let new_source = SynthSource::new();
    let old_source = SynthSource::new().with_tables(Arc::new(old_tables));
    let outfits = [
        (
            Appearance {
                gender: Gender::Female,
                skin: 0,
                hair_style: 1,
                hair_color: 0,
            },
            Equipment {
                armor: Some(DollGraphic::new(1)),
                boots: None,
                hat: None,
                weapon: None,
                shield: None,
            },
        ),
        (
            Appearance {
                gender: Gender::Male,
                skin: 1,
                hair_style: 3,
                hair_color: 2,
            },
            Equipment {
                armor: Some(DollGraphic::new(2)),
                boots: Some(DollGraphic::new(2)),
                hat: Some(DollGraphic::new(8)),
                weapon: Some(DollGraphic::new(24)),
                shield: Some(DollGraphic::new(10)),
            },
        ),
    ];
    for (appearance, equipment) in outfits {
        for direction in Direction::ALL {
            for action in [
                CharacterAction::Stand,
                CharacterAction::Walk,
                CharacterAction::Attack,
                CharacterAction::Cast,
                CharacterAction::SitChair,
                CharacterAction::SitFloor,
                CharacterAction::Ranged,
            ] {
                for frame in 0..4u8 {
                    let new = character_sprites(
                        appearance,
                        equipment,
                        direction,
                        action,
                        frame,
                        (100, 100),
                        &new_source,
                    );
                    let old = character_sprites(
                        appearance,
                        equipment,
                        direction,
                        action,
                        frame,
                        (100, 100),
                        &old_source,
                    );
                    assert_eq!(new.len(), old.len());
                    for (new, old) in new.iter().zip(old.iter()) {
                        assert_eq!(new.dst, (old.dst.0 - 9, old.dst.1 - 8));
                        assert_eq!(new.src_rect, old.src_rect);
                        assert_eq!(new.flip_x, old.flip_x);
                        assert_eq!(new.blend, old.blend);
                        assert_eq!(
                            new_source.pixels(new.src).expect("new cell pixels").pixels,
                            old_source.pixels(old.src).expect("old cell pixels").pixels,
                            "the composed cell itself is unchanged"
                        );
                    }
                }
            }
        }
    }
}
