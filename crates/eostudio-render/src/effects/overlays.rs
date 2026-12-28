//! Weapon swing effects, health bars and label/balloon anchors.
//!
//! Values and fixed places come from `eostudio_core::client_tables`; the
//! geometry of the HUD sheet cells is from `K/Gfx_interface.cpp` and
//! `docs/rendering/actors.md` §3.2-3.3.

use eostudio_core::client_tables::{ClientConstant, ClientTables, PlaceId};

use crate::actors::Direction;
use crate::types::{BitmapRef, BitmapSource, Blend, IRect, Sprite};

use super::clamp_i32;

/// The `gfx002` weapon swing-effect sheet (`docs/rendering/actors.md` §2).
pub const SWING_SHEET: BitmapRef = BitmapRef::new(2, 140);
/// The `gfx002` HUD sheet holding health-bar and damage sprites
/// (`K/Gfxprotection.h:68`, `docs/rendering/actors.md` §3.3).
pub const HUD_SHEET: BitmapRef = BitmapRef::new(2, 158);

/// Which actor's health bar is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthBarTarget {
    Npc,
    Player,
}

/// The player's current pose for placing the health bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthBarPose {
    Normal,
    Floor,
    Chair,
}

/// Sprites for a weapon's swing effect on a player attack frame.
///
/// The client draws this after the player sprite when attacking at attack
/// frame >= 2, with weapon > 0 and not ranged, half blended from `gfx002`
/// resource 140 (`K/TMainForm.cpp:1850-1879`; `K/Gfx_interface.cpp:580-589`).
pub fn swing_effect_sprites(
    source: &dyn BitmapSource,
    weapon_graphic: i64,
    direction: Direction,
    tile_anchor: (i32, i32),
) -> Vec<Sprite> {
    let tables = source.client_tables();
    let Some(weapon) = tables.weapon(weapon_graphic) else {
        return Vec::new();
    };
    if weapon.ranged {
        return Vec::new();
    }
    let cell = tables.constant(ClientConstant::SwingCellSize) as i32;
    if cell <= 0 {
        return Vec::new();
    }
    let row = i32::from(weapon.swing_effect);
    let col = i32::from(direction.as_u8());
    let base = tables.place(PlaceId::SwingAnchor);
    let offset = tables.place(match direction {
        Direction::Down => PlaceId::SwingDown,
        Direction::Left => PlaceId::SwingLeft,
        Direction::Up => PlaceId::SwingUp,
        Direction::Right => PlaceId::SwingRight,
    });
    vec![Sprite {
        src: SWING_SHEET,
        src_rect: Some(IRect::new(col * cell, row * cell, cell, cell)),
        dst: (
            tile_anchor
                .0
                .saturating_add(base.x)
                .saturating_add(offset.x),
            tile_anchor
                .1
                .saturating_add(base.y)
                .saturating_add(offset.y),
        ),
        flip_x: false,
        blend: Blend::Half,
    }]
}

/// Sprites for an actor's overhead health bar: shadow (half blend), frame and
/// fill, using the HUD sheet rectangles (`K/Gfx_interface.cpp:211-218,351-358`;
/// `K/Gfx_global_npcs.cpp:214-254`; `K/Gfx_global_sprites.cpp:1534-1578`).
///
/// `origin` is the NPC label point (`anchor + head height` already applied by
/// the caller) for [`HealthBarTarget::Npc`], or the player's screen anchor
/// point `(tile origin + character anchor)` for [`HealthBarTarget::Player`].
pub fn health_bar_sprites(
    source: &dyn BitmapSource,
    target: HealthBarTarget,
    pose: HealthBarPose,
    origin: (i32, i32),
    percent: i32,
    style: u8,
) -> Vec<Sprite> {
    let tables = source.client_tables();
    let (place, fill_place, gender_shift) = match target {
        HealthBarTarget::Npc => (PlaceId::NpcHealth, PlaceId::NpcHealthFill, false),
        HealthBarTarget::Player => match pose {
            HealthBarPose::Normal => (PlaceId::PlayerHealth, PlaceId::PlayerHealthFill, true),
            HealthBarPose::Floor => (PlaceId::PlayerHealthFloor, PlaceId::PlayerHealthFill, true),
            HealthBarPose::Chair => (PlaceId::PlayerHealthChair, PlaceId::PlayerHealthFill, true),
        },
    };
    // The player health bar's y is shifted by 2*gender in the client. The
    // caller's origin carries the anchor; the gender shift is already encoded
    // in the table-independent place used by the preview unless a gendered
    // caller adds it. Keep zero extra shift here so tables are the only source.
    let gender_shift = if gender_shift { 0 } else { 0 };
    let frame_place = tables.place(place);
    let fill_offset = tables.place(fill_place);
    let x = clamp_i32(i64::from(origin.0) + i64::from(frame_place.x));
    let y = clamp_i32(i64::from(origin.1) + i64::from(frame_place.y) - i64::from(gender_shift));
    let scale = tables
        .constant(ClientConstant::HealthBarScalePercent)
        .max(0) as i64;
    let percent = i64::from(percent.clamp(0, 100));
    let fill_width = clamp_i32(percent.saturating_mul(scale) / 100);
    let color: i64 = match style {
        0 if fill_width <= 5 => 2,
        0 if fill_width <= 12 => 1,
        0 => 0,
        1 => 4,
        2 => 5,
        _ => return Vec::new(),
    };
    let mut sprites = Vec::with_capacity(3);
    sprites.push(Sprite {
        src: HUD_SHEET,
        src_rect: Some(IRect::new(0, 77, 40, 7)),
        dst: (x, y),
        flip_x: false,
        blend: Blend::Half,
    });
    sprites.push(Sprite {
        src: HUD_SHEET,
        src_rect: Some(IRect::new(0, 28, 40, 7)),
        dst: (x, y),
        flip_x: false,
        blend: Blend::Keyed,
    });
    if fill_width > 0 {
        sprites.push(Sprite {
            src: HUD_SHEET,
            src_rect: Some(IRect::new(2, clamp_i32(7 * color + 37), fill_width, 3)),
            dst: (
                x.saturating_add(fill_offset.x),
                y.saturating_add(fill_offset.y),
            ),
            flip_x: false,
            blend: Blend::Keyed,
        });
    }
    sprites
}

/// The top-left of a name tag, matched to the client's centred label formula.
pub fn npc_name_position(
    tables: &ClientTables,
    tile_anchor: (i32, i32),
    head_height: i32,
    text_width: i32,
    text_height: i32,
) -> (i32, i32) {
    let place = tables.place(PlaceId::NpcName);
    let bias = tables.constant(ClientConstant::NameWidthBias) as i32;
    let x = tile_anchor
        .0
        .saturating_add(place.x)
        .saturating_sub((text_width.saturating_sub(bias)) / 2);
    let y = tile_anchor
        .1
        .saturating_add(place.y)
        .saturating_sub(text_height)
        .saturating_sub(head_height);
    (x, y)
}

/// The top-left of an item hover name label.
pub fn item_name_position(
    tables: &ClientTables,
    tile_anchor: (i32, i32),
    text_width: i32,
    text_height: i32,
) -> (i32, i32) {
    let place = tables.place(PlaceId::ItemName);
    let bias = tables.constant(ClientConstant::NameWidthBias) as i32;
    (
        tile_anchor
            .0
            .saturating_add(place.x)
            .saturating_sub((text_width.saturating_sub(bias)) / 2),
        tile_anchor
            .1
            .saturating_add(place.y)
            .saturating_sub(text_height),
    )
}

/// The top-left of a player's hover name tag.
pub fn player_name_position(
    tables: &ClientTables,
    tile_anchor: (i32, i32),
    gender: i32,
    text_width: i32,
    text_height: i32,
) -> (i32, i32) {
    let place = tables.place(PlaceId::PlayerName);
    let bias = tables.constant(ClientConstant::NameWidthBias) as i32;
    let gender_step = tables.constant(ClientConstant::GenderLabelOffset) as i32;
    (
        tile_anchor
            .0
            .saturating_add(place.x)
            .saturating_sub((text_width.saturating_sub(bias)) / 2),
        tile_anchor
            .1
            .saturating_add(place.y)
            .saturating_sub(text_height)
            .saturating_sub(gender_step.saturating_mul(gender)),
    )
}

/// The top-left of a player's own text label.
pub fn player_text_position(
    tables: &ClientTables,
    tile_anchor: (i32, i32),
    gender: i32,
    text_width: i32,
    text_height: i32,
) -> (i32, i32) {
    let place = tables.place(PlaceId::PlayerText);
    let bias = tables.constant(ClientConstant::NameWidthBias) as i32;
    let gender_step = tables.constant(ClientConstant::GenderLabelOffset) as i32;
    (
        tile_anchor
            .0
            .saturating_add(place.x)
            .saturating_sub((text_width.saturating_sub(bias)) / 2),
        tile_anchor
            .1
            .saturating_add(place.y)
            .saturating_sub(text_height)
            .saturating_sub(gender_step.saturating_mul(gender)),
    )
}

/// The top-left of an NPC speech balloon (bubble height already includes its
/// own padding; `text_height` is the measured text surface height).
pub fn npc_balloon_position(
    tables: &ClientTables,
    tile_anchor: (i32, i32),
    head_height: i32,
    text_width: i32,
    text_height: i32,
) -> (i32, i32) {
    let place = tables.place(PlaceId::NpcBalloon);
    (
        tile_anchor
            .0
            .saturating_add(place.x)
            .saturating_sub(text_width / 2),
        tile_anchor
            .1
            .saturating_add(place.y)
            .saturating_sub(text_height)
            .saturating_sub(head_height),
    )
}

/// The top-left of a player speech balloon.
pub fn player_balloon_position(
    tables: &ClientTables,
    tile_anchor: (i32, i32),
    gender: i32,
    text_width: i32,
    text_height: i32,
) -> (i32, i32) {
    let place = tables.place(PlaceId::PlayerBalloon);
    let gender_step = tables.constant(ClientConstant::GenderLabelOffset) as i32;
    (
        tile_anchor
            .0
            .saturating_add(place.x)
            .saturating_sub(text_width / 2),
        tile_anchor
            .1
            .saturating_add(place.y)
            .saturating_sub(text_height)
            .saturating_sub(gender_step.saturating_mul(gender)),
    )
}
